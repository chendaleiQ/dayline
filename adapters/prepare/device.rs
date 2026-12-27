//! Offline access to LARP's actual device and content-addressed translation cache.
use anyhow::{Result, ensure};
use larp_shader::emit::{HostShader, host::Host};
use std::sync::atomic::{AtomicBool, Ordering};

pub fn host() -> Result<Host> {
    let host = crate::host::host().ok_or_else(|| anyhow::anyhow!("No compatible D3D12 device"))?;
    crate::descriptor::host::probe_view_limit();
    Ok(Host {
        device: host.device.clone(),
    })
}

pub struct Preparation {
    host: Host,
    stub: HostShader,
    failed: &'static AtomicBool,
}

impl Preparation {
    pub fn open(dir: std::path::PathBuf) -> Result<Self> {
        crate::shader_cache::use_shader_cache(dir);
        Ok(Self {
            host: host()?,
            stub: larp_shader::emit::host::stub_ps(),
            failed: larp_pipeline::Cache::dayline_offline_writes(),
        })
    }

    pub fn workers(&self) -> usize {
        crate::pipeline::dayline_workers()
    }

    pub fn counts(&self) -> (u64, u64) {
        crate::shader_cache::counts()
    }

    pub fn check_writes(&self) -> Result<()> {
        ensure!(
            !self.failed.load(Ordering::Relaxed),
            "Shader cache write failed. Check disk space and permissions."
        );
        Ok(())
    }

    // Only successful translations through the gameplay cache count as
    // prepared. The driver check uses the selected replacement when available.
    pub fn prepare(&self, bytes: &[u8], hash: blake3::Hash) -> Outcome {
        use larp_shader::HwStage;
        let hex = hash.to_hex();
        let name = &hex[..16];
        // Match gameplay's cache key and register layout for replacement shaders.
        let console = larp_shader::emit::moves_user_data()
            && ["pixel", "compute", "vertex", "mesh"]
                .into_iter()
                .any(|stage| crate::shader_replace::has(name, stage));
        let translated = if console {
            crate::shader_cache::host_shader_console_layout(bytes, Some(hash.as_bytes()))
        } else {
            crate::shader_cache::host_shader(bytes, Some(hash.as_bytes()), false)
        };
        let Ok((mut shader, _)) = translated else {
            return Outcome::Skipped;
        };
        if crate::pipeline::dayline_skip(name) {
            return Outcome::Translated;
        }
        if let Some(stage) = crate::shader_replace::stage_name(shader.stage) {
            crate::shader_replace::apply(name, stage, &mut shader, console);
        }
        let checked = match shader.stage {
            HwStage::Cs => self.host.compute_pipeline(&shader),
            HwStage::Vs => self.host.pipeline(&shader, &self.stub),
            HwStage::Ms => self.host.mesh_pipeline(&shader, &self.stub),
            HwStage::Ps => larp_shader::emit::host::stub_vs(&shader)
                .and_then(|vs| self.host.pipeline(&vs, &shader)),
            _ => return Outcome::Translated,
        };
        Outcome::Checked(checked.is_ok())
    }
}

pub enum Outcome {
    Skipped,
    Translated,
    Checked(bool),
}

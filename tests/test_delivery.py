"""Offline protocol tests using a throwaway signing pair and local subprocesses."""
import contextlib
import hashlib
import io
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

DEPLOY = Path(__file__).resolve().parents[1] / 'deploy'
sys.path.insert(0, str(DEPLOY))
import publish
import receive


class DeliveryTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        base = Path(temp.name)
        self.origin = base / 'origin'
        self.local = base / 'local'
        self.origin.mkdir()
        self.local.mkdir()
        self.key = base / 'test.pem'
        subprocess.run(['openssl', 'genpkey', '-algorithm', 'Ed25519', '-out', self.key], check=True)
        public = subprocess.check_output(['openssl', 'pkey', '-in', self.key, '-pubout', '-outform', 'DER'])
        pub = base / 'index.pub'
        pub.write_text(public[-32:].hex() + '\n')
        self.enterContext(patch.object(receive, 'PUBLIC_KEY', pub))
        self.receiver = base / 'receive.py'
        shutil.copyfile(DEPLOY / 'receive.py', self.receiver)
        self.data = {name: name.encode() for name in receive.FILES}

    def release(self, tag='v0.1.1'):
        row = {'tag': tag}
        for name, (size, digest) in receive.FILES.items():
            row[size] = len(self.data[name])
            row[digest] = hashlib.sha256(self.data[name]).hexdigest()
        return row

    def sign(self, rows, product='dayline'):
        payload = json.dumps(dict(product=product, schema=1, releases=rows), ensure_ascii=False)
        source = self.local / 'payload'
        source.write_text(payload, encoding='utf-8')
        signature = subprocess.check_output(['openssl', 'pkeyutl', '-sign', '-rawin', '-inkey',
                                             self.key, '-in', source])
        return json.dumps(dict(payload=payload, signature=signature.hex())).encode() + b'\n'

    def handle(self, wire):
        out = io.StringIO()
        receive.handle(self.origin, io.BytesIO(wire), out)
        return out.getvalue()

    def frame(self, names):
        return b''.join(str(len(self.data[name])).encode() + b'\n' + self.data[name] for name in names)

    def test_signed_index_rules(self):
        row = self.release()
        big = dict(row, size=550 << 20)
        self.assertEqual(receive.verify(self.sign([big])), [big])
        for rows in ([], [dict(row, tag='../v1.0.0')], [dict(row, size=True)],
                     [dict(row, size=receive.FILE_LIMIT + 1)], [dict(row, source_sha256='bad')],
                     [row, row], [row, self.release('v0.1.10')],
                     [self.release(f'v0.1.{n}') for n in range(11, 0, -1)]):
            with self.subTest(rows=rows), self.assertRaises(ValueError):
                self.handle(self.sign(rows))
        del row['sums_size']
        with self.assertRaises(KeyError):
            self.handle(self.sign([row]))
        with self.assertRaises(ValueError):
            self.handle(self.sign([self.release()], product='other'))
        with self.assertRaises(ValueError):
            self.handle(self.sign([self.release()]).replace(b'v0.1.1', b'v0.1.2'))
        self.assertFalse((self.origin / 'index.json').exists())

    def test_interrupted_first_release_and_repair(self):
        row = self.release()
        line = self.sign([row])
        first, *rest = self.data
        wire = line + self.frame(self.data)
        with self.assertRaises(ValueError):
            self.handle(wire[:-1])
        folder = self.origin / row['tag']
        self.assertEqual((folder / first).read_bytes(), self.data[first])
        self.assertFalse((folder / rest[-1]).exists())
        self.assertFalse((self.origin / 'index.json').exists())
        self.assertEqual(self.handle(line + self.frame(rest[-1:])), f"{row['tag']}/{rest[-1]}\nOK\n")
        self.assertEqual(self.handle(line), 'OK\n')
        (folder / first).write_bytes(b'broken')
        with self.assertRaises(ValueError):
            self.handle(line + self.frame([first])[:-1] + b'!')
        self.assertEqual((folder / first).read_bytes(), b'broken')
        self.handle(line + self.frame([first]))
        self.assertEqual((folder / first).read_bytes(), self.data[first])
        self.assertEqual((self.origin / 'index.json').read_bytes(), line)

    def test_rollback_and_rewrite_protection(self):
        row = self.release('v0.1.10')
        line = self.sign([row])
        self.handle(line + self.frame(self.data))
        index = self.origin / 'index.json'
        index.write_bytes(b'invalid')
        newer = self.release('v0.2.0')
        rewrite = dict(row, setup_sha256='0' * 64)
        for rows in ([self.release('v0.1.9')], [rewrite], [newer], [newer, rewrite]):
            with self.assertRaises(ValueError):
                self.handle(self.sign(rows) + self.frame(self.data))
        self.assertEqual(self.handle(line), 'OK\n')
        self.assertEqual(index.read_bytes(), line)
        (self.origin / row['tag'] / 'Dayline-Source.zip').unlink()
        with self.assertRaisesRegex(ValueError, 'rollback asset'):
            self.handle(self.sign([newer, row]))
        self.assertEqual(index.read_bytes(), line)
        index.write_bytes(b'invalid')
        (self.origin / '.verified').write_bytes(b'invalid')
        with self.assertRaises(ValueError):
            self.handle(line)

    def test_safe_retention(self):
        rows = [self.release(f'v0.1.{n}') for n in range(10, 0, -1)]
        for row in rows[1:]:
            folder = self.origin / row['tag']
            folder.mkdir()
            for name, data in self.data.items():
                (folder / name).write_bytes(data)
        self.handle(self.sign(rows) + self.frame(self.data))
        oldest = self.origin / rows[-1]['tag']
        (oldest / 'notes').touch()
        extra = self.origin / 'v0.0.1'
        extra.mkdir()
        (extra / 'Dayline-Win64.zip').touch()
        self.handle(self.sign([self.release('v0.1.11')] + rows[:-1]) + self.frame(self.data))
        self.assertEqual(list(oldest.iterdir()), [oldest / 'notes'])
        self.assertTrue((extra / 'Dayline-Win64.zip').exists())
        (self.origin / 'v0.1.12').symlink_to(extra, target_is_directory=True)
        with self.assertRaises(ValueError):
            self.handle(self.sign([self.release('v0.1.12'), self.release('v0.1.11')] + rows[:-2]))
        self.assertEqual((extra / 'Dayline-Win64.zip').read_bytes(), b'')

    def test_part_retry_and_bad_assembly(self):
        token = '1' * 32
        work = self.origin / ('.parts-' + token)
        work.mkdir()
        size = (1 << 20) + 3
        (work / 'size').write_text(str(size))
        header = f'PART {token} 7\n'.encode()
        lane = b'a' * receive.part_size(size, 7)
        self.assertEqual(self.handle(header + lane), 'OK\n')
        for bad in (lane[:-1], lane + b'a'):
            with self.assertRaises(ValueError):
                self.handle(header + bad)
            self.assertEqual((work / '7').read_bytes(), lane)
        self.data['Dayline-Win64.zip'] = b'a' * size
        with self.assertRaises(FileNotFoundError):
            self.handle(b'PARALLEL\n' + self.sign([self.release()]) + b'DONE\n')
        self.assertFalse((self.origin / 'index.json').exists())
        self.assertEqual(list(self.origin.glob('.parts-*')), [work])

    def test_delta_rejects_out_of_range_reads_and_extra_bytes(self):
        import struct
        base = self.local / 'base'
        base.write_bytes(b'hello')
        for bad in [struct.pack('>II', 2, 5), struct.pack('>II', 0, 0),
                    struct.pack('>II', 0, 5) + b'x', struct.pack('>II', 0xffffffff, 5) + b'hi']:
            with self.assertRaises(ValueError):
                receive.restore_blocks(io.BytesIO(bad), base, io.BytesIO(), 5, hashlib.sha256())

    def test_delta_from_retained_version(self):
        cmd = [sys.executable, '-I', '-B', '-c',
               "import runpy, sys, pathlib; receiver = runpy.run_path(sys.argv[1]); "
               "receiver['handle'](pathlib.Path(sys.argv[2]), sys.stdin.buffer, sys.stdout)",
               str(self.receiver), str(self.origin)]
        history = []
        log = io.StringIO()
        for n in range(1, 4):
            self.data['Dayline-Win64.zip'] = b'x' * (3 << 20) + bytes([n]) * ((2 << 20) if n == 3 else 12345)
            head = self.release('v0.1.' + str(n))
            history.insert(0, head)
            local = self.local / head['tag']
            local.mkdir()
            for name, data in self.data.items():
                (local / name).write_bytes(data)
            (self.local / 'index.json').write_bytes(self.sign(history))
            with contextlib.redirect_stdout(log):
                publish.transfer(cmd, *publish.manifest(self.local))
            self.assertEqual(receive.verify((self.origin / 'index.json').read_bytes()), history)
            for name, data in self.data.items():
                self.assertEqual((self.origin / head['tag'] / name).read_bytes(), data)
        self.assertEqual(log.getvalue().count('Reusing verified blocks: Dayline-Win64.zip'), 2)

    def test_parallel_round_trip(self):
        # Local processes stand in for the forced SSH command, including all eight lanes.
        cmd = [sys.executable, '-I', '-B', '-c',
               "import runpy, sys, pathlib; receiver = runpy.run_path(sys.argv[1]); "
               "receiver['handle'](pathlib.Path(sys.argv[2]), sys.stdin.buffer, sys.stdout)",
               str(self.receiver), str(self.origin)]
        self.data['Dayline-Win64.zip'] = bytes(range(251)) * 9001
        row = dict(self.release(), notes='中文\n说明')
        local = self.local / row['tag']
        local.mkdir()
        for name, data in self.data.items():
            (local / name).write_bytes(data)
        (self.local / 'index.json').write_text(json.dumps(json.loads(self.sign([row])), indent=2))
        log = io.StringIO()
        with contextlib.redirect_stdout(log):
            publish.transfer(cmd, *publish.manifest(self.local))
            publish.transfer(cmd, *publish.manifest(self.local))
        self.assertEqual(log.getvalue().count('Uploading'), len(self.data))
        self.assertEqual(receive.verify((self.origin / 'index.json').read_bytes()), [row])
        for name, data in self.data.items():
            self.assertEqual((self.origin / row['tag'] / name).read_bytes(), data)
        self.assertEqual(list(self.origin.glob('.parts-*')), [])
        (local / 'Dayline-Setup.exe').write_bytes(b'tampered')
        with self.assertRaises(ValueError):
            publish.manifest(self.local)


if __name__ == '__main__':
    unittest.main()

"""Exercise the COS publisher offline, with a private test key and an in-memory bucket."""
import hashlib
import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'deploy'))
import cos_sync as cos
import receive
import sign


class Bucket(cos.Mirror):
    def __init__(self):
        super().__init__(self)
        self.objects = {}
        self.writes = []

    def put_object(self, **kwargs):
        assert kwargs['Bucket'] == cos.BUCKET
        assert kwargs['Key'].startswith('dayline-updates/')
        assert kwargs['ACL'] == 'public-read'
        name = kwargs['Key'][len(cos.PREFIX):]
        data = kwargs['Body'].read()
        assert kwargs['ContentLength'] == len(data)
        assert kwargs['Metadata']['sha256'] == hashlib.sha256(data).hexdigest()
        assert name == cos.INDEX or name not in self.objects
        self.writes.append(name)
        self.objects[name] = data, kwargs['Metadata']['sha256']

    def public(self, name, method='GET'):
        if name not in self.objects:
            return None
        data, digest = self.objects[name]
        stream = io.BytesIO(data if method == 'GET' else b'')
        stream.headers = {'Content-Length': str(len(data)), 'x-amz-meta-sha256': digest}
        return stream


class CosTests(unittest.TestCase):
    def setUp(self):
        base = self.enterContext(tempfile.TemporaryDirectory())
        self.root = Path(base)
        self.key = self.root / 'test.pem'
        public = self.root / 'index.pub'
        subprocess.run(['openssl', 'genpkey', '-algorithm', 'Ed25519', '-out', self.key], check=True)
        der = subprocess.check_output(['openssl', 'pkey', '-in', self.key, '-pubout', '-outform', 'DER'])
        public.write_text(der[-32:].hex())
        self.enterContext(patch.object(receive, 'PUBLIC_KEY', public))
        self.bucket = Bucket()
        self.index = self.root / 'index.json'
        (self.root / '.lock').touch()
        self.older = self.release('v0.1.7', [])
        self.newer = self.release('v0.1.8', receive.verify(self.older))
        self.index.write_bytes(self.newer)

    def release(self, tag, prior):
        folder = self.root / tag
        folder.mkdir()
        for name in receive.FILES:
            (folder / name).write_bytes((tag + name).encode())
        (folder / sign.SUMS).write_bytes(sign.checksums(folder))
        return sign.sign(sign.entry(folder), prior, self.key)

    def sync(self):
        cos.sync(self.root, self.bucket)

    def test_backfill_index_last_and_repair_missing_only(self):
        (self.root / 'v0.1.8' / 'private.zip').write_bytes(b'local')
        self.sync()
        self.assertEqual(len(self.bucket.writes), 9)
        self.assertEqual(self.bucket.writes[-1], 'index.json')
        self.assertEqual(self.bucket.read_index(), self.newer)
        self.assertNotIn('v0.1.8/private.zip', self.bucket.objects)
        self.bucket.writes.clear()
        self.sync()
        self.assertFalse(self.bucket.writes)
        del self.bucket.objects['v0.1.7/Dayline-Setup.exe']
        self.sync()
        self.assertEqual(self.bucket.writes, ['v0.1.7/Dayline-Setup.exe'])

    def test_invalid_signature_or_rollback_is_never_published(self):
        self.index.write_bytes(self.newer.replace(b'dayline', b'unknown'))
        with self.assertRaises(ValueError):
            self.sync()
        self.assertFalse(self.bucket.writes)
        self.index.write_bytes(self.newer)
        self.sync()
        self.index.write_bytes(self.older)
        with self.assertRaisesRegex(ValueError, 'downgrade'):
            self.sync()
        self.assertEqual(self.bucket.read_index(), self.newer)

    def test_partial_transfer_does_not_advance_index_or_trust_unverified_metadata(self):
        self.index.write_bytes(self.older)
        self.sync()
        self.index.write_bytes(self.newer)
        path = self.root / 'v0.1.8/Dayline-Setup.exe'
        original = path.read_bytes()
        path.write_bytes(b'corrupt')
        with self.assertRaisesRegex(ValueError, 'corrupt'):
            self.sync()
        self.assertEqual(self.bucket.read_index(), self.older)
        path.write_bytes(original)
        name = 'v0.1.8/Dayline-Win64.zip'
        data, digest = self.bucket.objects[name]
        self.bucket.objects[name] = (b'!' * len(data), digest)
        with self.assertRaisesRegex(ValueError, 'verification failed'):
            self.sync()
        self.assertEqual(self.bucket.read_index(), self.older)
        self.bucket.objects[name] = data, digest
        self.sync()
        self.assertEqual(self.bucket.read_index(), self.newer)
        self.assertEqual(self.bucket.writes.count(name), 1)

    def test_source_change_before_index_swap_aborts(self):
        read = self.bucket.read_index
        with patch.object(self.bucket, 'read_index', side_effect=[None, self.older]):
            with self.assertRaisesRegex(ValueError, 'changed during'):
                self.sync()
        self.assertIsNone(read())

    def test_conflicting_public_bytes_are_not_overwritten(self):
        name = 'v0.1.8/Dayline-Win64.zip'
        self.bucket.objects[name] = b'conflict', 'ab' * 32
        with self.assertRaisesRegex(ValueError, 'Conflicting'):
            self.sync()
        self.assertFalse(self.bucket.writes)

    def test_unrelated_private_data_must_not_be_uploaded(self):
        path = self.root / 'v0.1.8/Dayline-Win64.zip'
        path.unlink()
        path.symlink_to(self.key)
        with self.assertRaises(ValueError):
            self.sync()
        self.assertFalse(self.bucket.writes)

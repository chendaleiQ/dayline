"""R2 propagation with real Dayline signatures and a strict in-memory S3 double."""
import base64
import hashlib
import io
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch, Mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'deploy'))
import r2mirror as r2
import r2setup
import receive
import sign


class Missing(Exception):
    response = {'Error': {'Code': 'NoSuchKey'}}


class Storage:
    def __init__(self):
        self.objects = {}
        self.writes = []

    def head_object(self, Bucket, Key):
        assert Bucket == r2.BUCKET
        if Key not in self.objects:
            raise Missing()
        data, meta = self.objects[Key]
        return dict(ContentLength=len(data), ETag='"' + hashlib.md5(data).hexdigest() + '"',
                    Metadata=meta)

    def get_object(self, Bucket, Key):
        info = self.head_object(Bucket, Key)
        return dict(**info, Body=io.BytesIO(self.objects[Key][0]))

    def put_object(self, Bucket, Key, Body, **headers):
        assert Bucket == r2.BUCKET
        if 'IfMatch' in headers:
            assert Key == r2.INDEX and self.head_object(Bucket, Key)['ETag'] == headers['IfMatch']
        else:
            assert headers['IfNoneMatch'] == '*' and Key not in self.objects
        if Key == r2.INDEX:
            assert 'no-store' in headers['CacheControl']
            data = Body
        else:
            data = Body.read()
            assert headers['ContentLength'] == len(data)
            assert headers['Metadata']['sha256'] == hashlib.sha256(data).hexdigest()
            assert headers['ContentMD5'] == base64.b64encode(hashlib.md5(data).digest()).decode()
            assert 'immutable' in headers['CacheControl']
        self.writes.append(Key)
        self.objects[Key] = data, headers.get('Metadata', {})
        return self.head_object(Bucket, Key)

    def delete_object(self, Bucket, Key):
        assert Bucket == r2.BUCKET and Key.startswith(r2.PREFIX)
        del self.objects[Key]


class ReplicaTests(unittest.TestCase):
    def setUp(self):
        import subprocess
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.root = Path(root.name)
        self.pem = self.root / 'pair'
        pub = self.root / 'public'
        subprocess.run(['openssl', 'genpkey', '-algorithm', 'Ed25519', '-out', self.pem], check=True)
        pub.write_text(subprocess.check_output(['openssl', 'pkey', '-in', self.pem, '-pubout',
                                                '-outform', 'DER'])[-32:].hex())
        self.enterContext(patch.object(receive, 'PUBLIC_KEY', pub))
        self.s3 = Storage()
        self.index = self.root / 'index.json'
        self.release(1)

    def release(self, n):
        root = self.root / f'v0.1.{n}'
        root.mkdir()
        for name in receive.FILES:
            (root / name).write_text(f'{n}-{name}')
        (root / sign.SUMS).write_bytes(sign.checksums(root))
        previous = receive.verify(self.index.read_bytes()) if self.index.exists() else []
        self.index.write_bytes(sign.sign(sign.entry(root), previous, self.pem))

    def sync(self):
        r2.sync(self.s3, self.root)

    def test_recovery_idempotence_and_index_last(self):
        raw = self.index.read_bytes()
        self.sync()
        self.assertEqual(self.s3.writes[-1], r2.INDEX)
        self.assertEqual(len(self.s3.writes), 5)
        self.sync()
        self.assertEqual(len(self.s3.writes), 5)
        self.release(2)
        last = self.root / 'v0.1.2' / 'Dayline-Source.zip'
        good = last.read_bytes()
        last.write_bytes(b'damaged')
        with self.assertRaises(ValueError):
            self.sync()
        self.assertEqual(self.s3.objects[r2.INDEX][0], raw)
        last.write_bytes(good)
        self.sync()
        self.assertEqual(len(self.s3.writes), 10)
        self.assertEqual(self.s3.objects[r2.INDEX][0], self.index.read_bytes())
        self.index.write_bytes(raw)
        with self.assertRaises(ValueError):
            self.sync()

    def test_corrupt_manifest_conflict_or_access_denied_stops_publication(self):
        raw = self.index.read_bytes()
        self.index.write_bytes(raw.replace(b'dayline', b'changed'))
        with self.assertRaises(ValueError):
            self.sync()
        self.index.write_bytes(raw)
        with patch.object(self.s3, 'head_object', side_effect=PermissionError()), self.assertRaises(PermissionError):
            self.sync()
        self.s3.objects[r2.PREFIX + 'v0.1.1/Dayline-Win64.zip'] = (b'unknown', {})
        with self.assertRaises(ValueError):
            self.sync()
        self.assertEqual(self.s3.writes, [])

    def test_cleanup_only_previously_signed_releases(self):
        self.s3.objects['unrelated'] = (b'keep', {})
        self.sync()
        for i in range(2, 12):
            self.release(i)
        self.sync()
        self.assertEqual(len(self.s3.objects), 10 * 4 + 2)
        self.assertIn('unrelated', self.s3.objects)
        self.assertFalse(any('/v0.1.1/' in name for name in self.s3.objects))

    def test_do_not_bind_existing_private_bucket(self):
        api = Mock(side_effect=[dict(status='active', id='a'*32),
                                 [dict(status='active', name=r2setup.ZONE, id='b'*32,
                                       account={'id': 'c'*32})], {}, {'domains': []}])
        s3 = Mock()
        s3.list_objects_v2.return_value = {'Contents': [{'Key': 'private'}]}
        with patch.object(r2setup, 'api_request', return_value=api), patch.object(r2setup, 'client', return_value=s3):
            with self.assertRaisesRegex(RuntimeError, 'existing data'):
                r2setup.setup('test')
            self.assertEqual(api.call_count, 4)

#!/usr/bin/env python3
"""Initialize private S3-compatible buckets on RustFS using zero-dependency AWS SigV4."""
import datetime
import hashlib
import hmac
import os
import sys
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path


def load_dotenv(path: Path) -> None:
    if not path.is_file():
        return
    for raw in path.read_text(encoding='utf-8').splitlines():
        line = raw.strip()
        if not line or line.startswith('#') or '=' not in line:
            continue
        k, v = line.split('=', 1)
        os.environ.setdefault(k.strip(), v.strip())


def sign(key: bytes, msg: str) -> bytes:
    return hmac.new(key, msg.encode('utf-8'), hashlib.sha256).digest()


def s3_request(endpoint: str, region: str, access_key: str, secret_key: str, method: str, bucket: str):
    parsed = urllib.parse.urlparse(endpoint.rstrip('/'))
    host = parsed.netloc
    canonical_uri = f'/{bucket}'
    now = datetime.datetime.now(datetime.timezone.utc)
    amz_date = now.strftime('%Y%m%dT%H%M%SZ')
    date_stamp = now.strftime('%Y%m%d')
    payload_hash = hashlib.sha256(b'').hexdigest()

    canonical_headers = f'host:{host}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz_date}\n'
    signed_headers = 'host;x-amz-content-sha256;x-amz-date'
    canonical_request = f'{method}\n{canonical_uri}\n\n{canonical_headers}\n{signed_headers}\n{payload_hash}'

    credential_scope = f'{date_stamp}/{region}/s3/aws4_request'
    string_to_sign = (
        f'AWS4-HMAC-SHA256\n{amz_date}\n{credential_scope}\n'
        f'{hashlib.sha256(canonical_request.encode("utf-8")).hexdigest()}'
    )
    k_date = sign(('AWS4' + secret_key).encode('utf-8'), date_stamp)
    k_region = sign(k_date, region)
    k_service = sign(k_region, 's3')
    k_signing = sign(k_service, 'aws4_request')
    signature = hmac.new(k_signing, string_to_sign.encode('utf-8'), hashlib.sha256).hexdigest()

    auth_header = (
        f'AWS4-HMAC-SHA256 Credential={access_key}/{credential_scope}, '
        f'SignedHeaders={signed_headers}, Signature={signature}'
    )
    req = urllib.request.Request(
        f'{endpoint.rstrip("/")}{canonical_uri}',
        data=b'' if method == 'PUT' else None,
        method=method,
        headers={
            'Host': host,
            'x-amz-content-sha256': payload_hash,
            'x-amz-date': amz_date,
            'Authorization': auth_header,
        },
    )
    try:
        with urllib.request.urlopen(req, timeout=10) as resp:
            return resp.status, ''
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode('utf-8', errors='replace')


def main() -> int:
    root = Path(__file__).resolve().parents[2]
    load_dotenv(root / '.env')

    endpoint = os.environ.get('S3_ENDPOINT', 'http://127.0.0.1:9000')
    region = os.environ.get('S3_REGION', 'us-east-1')
    access_key = os.environ.get('S3_ACCESS_KEY', 'share_rustfs_dev')
    secret_key = os.environ.get('S3_SECRET_KEY', 'share_rustfs_dev_only')
    buckets = [
        os.environ.get('S3_BUCKET_RAW_SOURCES', 'share-raw-sources'),
        os.environ.get('S3_BUCKET_CLAIM_PROOFS', 'share-claim-proofs'),
    ]

    for b in buckets:
        status, body = s3_request(endpoint, region, access_key, secret_key, 'PUT', b)
        if status in (200, 204):
            print(f'Created private bucket: {b}')
        elif status == 409 or 'BucketAlreadyOwnedByYou' in body or 'BucketAlreadyExists' in body:
            print(f'Bucket already exists: {b}')
        else:
            print(f'Failed to initialize bucket {b}: HTTP {status} {body}', file=sys.stderr)
            return 1
    return 0


if __name__ == '__main__':
    raise SystemExit(main())

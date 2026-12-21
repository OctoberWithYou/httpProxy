"""Deterministic test PKI generator (test-only certificates; never trusted by the OS).

Uses the locally installed ``cryptography`` package only for generating PEM
material.  Nothing here is required by the product or by the E2E harness at
runtime - when ``cryptography`` is missing the functions raise ``PkiUnavailable``
and callers can fall back to the server's automatic self-signed certificate.

The bundle mirrors the certificate matrix in docs/test-plan.md section 4.4:
    ca.crt / ca.key                    test root CA (trust anchor for tests)
    server-good.crt/.key               SAN localhost + 127.0.0.1 + ::1 (leaf)
    server-good-chain.crt              leaf + root (leaf first, as config.md requires)
    server-localhost-only.crt/.key     SAN only DNS:localhost (hostname mismatch -> exit 3)
    target-good.crt/.key               HTTPS mock target leaf (same test CA)
    expired.crt/.key                   already expired leaf
    mismatch.crt / mismatch.key        valid cert paired with the wrong private key
    corrupted.crt                      unparsable PEM (negative tests)
    missing.key                        path that intentionally does not exist
"""
from __future__ import annotations

import argparse
import datetime as _dt
import hashlib
import ipaddress
import json
import sys
from dataclasses import asdict, dataclass, field
from pathlib import Path

try:  # optional tool dependency (already installed on the acceptance machine)
    from cryptography import x509
    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.asymmetric import ec
    from cryptography.x509.oid import ExtendedKeyUsageOID, NameOID

    HAVE_CRYPTOGRAPHY = True
except Exception:  # pragma: no cover - exercised only on machines without cryptography
    HAVE_CRYPTOGRAPHY = False


class PkiUnavailable(RuntimeError):
    """Raised when ``cryptography`` is not installed."""


def pki_available() -> bool:
    return HAVE_CRYPTOGRAPHY


def _require() -> None:
    if not HAVE_CRYPTOGRAPHY:
        raise PkiUnavailable(
            "the 'cryptography' package is required to generate test certificates; "
            "it is installed on the acceptance machine (51.0.1). Without it use the "
            "product's automatic <dataDir>/tls/self-signed.crt instead."
        )


def _utcnow() -> _dt.datetime:
    return _dt.datetime.now(_dt.timezone.utc)


def _pem_cert(cert) -> bytes:
    return cert.public_bytes(serialization.Encoding.PEM)


def _pem_key(key) -> bytes:
    return key.private_bytes(
        encoding=serialization.Encoding.PEM,
        format=serialization.PrivateFormat.PKCS8,
        encryption_algorithm=serialization.NoEncryption(),
    )


def _new_key():
    return ec.generate_private_key(ec.SECP256R1())


def _name(cn: str):
    return x509.Name([
        x509.NameAttribute(NameOID.ORGANIZATION_NAME, "httpx-e2e-test"),
        x509.NameAttribute(NameOID.COMMON_NAME, cn),
    ])


def generate_ca(cn: str = "httpx-e2e-test-root-ca", days: int = 3650) -> dict:
    """Create a self-signed test root CA (ECDSA P-256)."""
    _require()
    key = _new_key()
    now = _utcnow()
    subject = _name(cn)
    cert = (
        x509.CertificateBuilder()
        .subject_name(subject)
        .issuer_name(subject)
        .public_key(key.public_key())
        .serial_number(x509.random_serial_number())
        .not_valid_before(now - _dt.timedelta(days=1))
        .not_valid_after(now + _dt.timedelta(days=days))
        .add_extension(x509.BasicConstraints(ca=True, path_length=None), critical=True)
        .add_extension(
            x509.KeyUsage(
                digital_signature=True, content_commitment=False, key_encipherment=False,
                data_encipherment=False, key_agreement=False, key_cert_sign=True,
                crl_sign=True, encipher_only=False, decipher_only=False,
            ),
            critical=True,
        )
        .add_extension(x509.SubjectKeyIdentifier.from_public_key(key.public_key()), critical=False)
        .sign(key, hashes.SHA256())
    )
    return {"cert": cert, "key": key, "cert_pem": _pem_cert(cert), "key_pem": _pem_key(key)}


def issue_leaf(
    ca: dict,
    cn: str = "localhost",
    san_dns: tuple[str, ...] = ("localhost",),
    san_ips: tuple[str, ...] = ("127.0.0.1", "::1"),
    days: int = 365,
    expired: bool = False,
) -> dict:
    """Issue a server leaf signed by ``ca`` with explicit SAN entries."""
    _require()
    key = _new_key()
    now = _utcnow()
    if expired:
        not_before = now - _dt.timedelta(days=30)
        not_after = now - _dt.timedelta(days=1)
    else:
        not_before = now - _dt.timedelta(days=1)
        not_after = now + _dt.timedelta(days=days)
    alt_names: list[x509.GeneralName] = [x509.DNSName(name) for name in san_dns]
    alt_names += [x509.IPAddress(ipaddress.ip_address(ip)) for ip in san_ips]
    cert = (
        x509.CertificateBuilder()
        .subject_name(_name(cn))
        .issuer_name(ca["cert"].subject)
        .public_key(key.public_key())
        .serial_number(x509.random_serial_number())
        .not_valid_before(not_before)
        .not_valid_after(not_after)
        .add_extension(x509.BasicConstraints(ca=False, path_length=None), critical=True)
        .add_extension(
            x509.KeyUsage(
                digital_signature=True, content_commitment=False, key_encipherment=True,
                data_encipherment=False, key_agreement=False, key_cert_sign=False,
                crl_sign=False, encipher_only=False, decipher_only=False,
            ),
            critical=True,
        )
        .add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.SERVER_AUTH]), critical=False)
        .add_extension(x509.SubjectAlternativeName(alt_names), critical=False)
        .add_extension(x509.SubjectKeyIdentifier.from_public_key(key.public_key()), critical=False)
        .add_extension(
            x509.AuthorityKeyIdentifier.from_issuer_public_key(ca["key"].public_key()),
            critical=False,
        )
        .sign(ca["key"], hashes.SHA256())
    )
    return {
        "cert": cert, "key": key, "cert_pem": _pem_cert(cert), "key_pem": _pem_key(key),
        "chain_pem": _pem_cert(cert) + ca["cert_pem"],
    }


def generate_self_signed(
    cn: str = "localhost",
    san_dns: tuple[str, ...] = ("localhost",),
    san_ips: tuple[str, ...] = ("127.0.0.1", "::1"),
    days: int = 365,
) -> dict:
    """Generate a standalone self-signed leaf (no test CA)."""
    _require()
    key = _new_key()
    now = _utcnow()
    alt_names: list[x509.GeneralName] = [x509.DNSName(name) for name in san_dns]
    alt_names += [x509.IPAddress(ipaddress.ip_address(ip)) for ip in san_ips]
    subject = _name(cn)
    cert = (
        x509.CertificateBuilder()
        .subject_name(subject)
        .issuer_name(subject)
        .public_key(key.public_key())
        .serial_number(x509.random_serial_number())
        .not_valid_before(now - _dt.timedelta(days=1))
        .not_valid_after(now + _dt.timedelta(days=days))
        .add_extension(x509.BasicConstraints(ca=False, path_length=None), critical=True)
        .add_extension(x509.SubjectAlternativeName(alt_names), critical=False)
        .add_extension(x509.SubjectKeyIdentifier.from_public_key(key.public_key()), critical=False)
        .sign(key, hashes.SHA256())
    )
    return {
        "cert": cert, "key": key, "cert_pem": _pem_cert(cert), "key_pem": _pem_key(key),
        "chain_pem": _pem_cert(cert),
    }


def _write(path: Path, data: bytes) -> None:
    path.write_bytes(data)


def fingerprint_der(der: bytes) -> str:
    """SHA-256 hex fingerprint of a DER certificate."""
    return hashlib.sha256(der).hexdigest()


def fingerprint_pem(pem: bytes) -> str:
    """SHA-256 hex fingerprint of a PEM certificate (DER bytes are hashed)."""
    _require()
    cert = x509.load_pem_x509_certificate(pem)
    return fingerprint_der(cert.public_bytes(serialization.Encoding.DER))


def fingerprint_file(path: str | Path, is_pem: bool = True) -> str:
    raw = Path(path).read_bytes()
    return fingerprint_pem(raw) if is_pem else fingerprint_der(raw)


@dataclass
class PkiBundle:
    """Paths of the generated material (all files live under ``directory``)."""

    directory: str
    ca_crt: str
    ca_key: str
    server_crt: str
    server_chain: str
    server_key: str
    server_localhost_only_crt: str
    server_localhost_only_chain: str
    server_localhost_only_key: str
    target_crt: str
    target_key: str
    expired_crt: str
    expired_key: str
    mismatch_crt: str
    mismatch_key: str
    corrupted_crt: str
    missing_key: str
    fingerprints: dict = field(default_factory=dict)

    def as_dict(self) -> dict:
        return asdict(self)


def write_bundle(directory: str | Path, hostname: str = "localhost") -> PkiBundle:
    """Generate the full test certificate bundle under ``directory``."""
    _require()
    root = Path(directory)
    root.mkdir(parents=True, exist_ok=True)

    ca = generate_ca()
    good = issue_leaf(ca, cn=hostname, san_dns=(hostname,), san_ips=("127.0.0.1", "::1"))
    local_only = issue_leaf(ca, cn=hostname, san_dns=(hostname,), san_ips=())
    target = issue_leaf(ca, cn="mock-target", san_dns=(hostname,), san_ips=("127.0.0.1", "::1"))
    expired = issue_leaf(ca, cn=hostname, san_dns=(hostname,), san_ips=("127.0.0.1", "::1"), expired=True)
    other = issue_leaf(ca, cn="other-key", san_dns=("other.invalid",), san_ips=())

    paths: dict[str, Path] = {
        "ca_crt": root / "ca.crt",
        "ca_key": root / "ca.key",
        "server_crt": root / "server-good.crt",
        "server_chain": root / "server-good-chain.crt",
        "server_key": root / "server-good.key",
        "server_localhost_only_crt": root / "server-localhost-only.crt",
        "server_localhost_only_chain": root / "server-localhost-only-chain.crt",
        "server_localhost_only_key": root / "server-localhost-only.key",
        "target_crt": root / "target-good.crt",
        "target_key": root / "target-good.key",
        "expired_crt": root / "expired.crt",
        "expired_key": root / "expired.key",
        "mismatch_crt": root / "mismatch.crt",
        "mismatch_key": root / "mismatch.key",
        "corrupted_crt": root / "corrupted.crt",
    }
    _write(paths["ca_crt"], ca["cert_pem"])
    _write(paths["ca_key"], ca["key_pem"])
    _write(paths["server_crt"], good["cert_pem"])
    _write(paths["server_chain"], good["chain_pem"])
    _write(paths["server_key"], good["key_pem"])
    _write(paths["server_localhost_only_crt"], local_only["cert_pem"])
    _write(paths["server_localhost_only_chain"], local_only["chain_pem"])
    _write(paths["server_localhost_only_key"], local_only["key_pem"])
    _write(paths["target_crt"], target["cert_pem"])
    _write(paths["target_key"], target["key_pem"])
    _write(paths["expired_crt"], expired["cert_pem"])
    _write(paths["expired_key"], expired["key_pem"])
    # mismatch: certificate of server-good with the private key of a different leaf
    _write(paths["mismatch_crt"], good["cert_pem"])
    _write(paths["mismatch_key"], other["key_pem"])
    paths["corrupted_crt"].write_text(
        "-----BEGIN CERTIFICATE-----\nnot-a-valid-certificate\n-----END CERTIFICATE-----\n",
        encoding="ascii",
    )
    missing_key = root / "missing.key"
    if missing_key.exists():
        missing_key.unlink()

    return PkiBundle(
        directory=str(root),
        **{name: str(path) for name, path in paths.items()},
        missing_key=str(missing_key),
        fingerprints={
            "ca": fingerprint_pem(ca["cert_pem"]),
            "server_good": fingerprint_pem(good["cert_pem"]),
            "target_good": fingerprint_pem(target["cert_pem"]),
        },
    )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Generate the httpProxy test PKI bundle")
    parser.add_argument("--out", required=True, help="output directory for PEM files")
    args = parser.parse_args(argv)
    try:
        bundle = write_bundle(args.out)
    except PkiUnavailable as exc:
        print(f"PKI_UNAVAILABLE: {exc}", file=sys.stderr)
        return 2
    print(json.dumps(bundle.as_dict(), ensure_ascii=True, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
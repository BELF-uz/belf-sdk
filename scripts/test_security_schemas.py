"""Offline structural checks for the shared v1 payload contracts."""
import json
import unittest
from pathlib import Path

from jsonschema import Draft202012Validator

ROOT = Path(__file__).resolve().parents[1]
KINDS = ("entitlement-lease", "device-proof", "organization-trust-policy", "package-metadata")


def load(path):
    return json.loads(path.read_text(encoding="utf-8"))


class SecurityContracts(unittest.TestCase):
    def setUp(self):
        self.schemas = {}
        self.examples = {}
        for kind in KINDS:
            schema = load(ROOT / "protocol" / f"{kind}-v1.schema.json")
            Draft202012Validator.check_schema(schema)
            self.schemas[kind] = Draft202012Validator(schema)
            self.examples[kind] = load(ROOT / "fixtures/security/v1" / f"{kind}.json")

    def test_closed_payloads_and_required_claims(self):
        for kind, validator in self.schemas.items():
            sample = self.examples[kind]
            validator.validate(sample)
            for field in validator.schema["required"]:
                with self.subTest(kind=kind, field=field):
                    self.assertFalse(validator.is_valid({k: v for k, v in sample.items() if k != field}))
            for mutation in ({"schemaVersion": 2}, {"reviewed": True}, {"price": 99}):
                self.assertFalse(validator.is_valid({**sample, **mutation}))
            for other in set(KINDS) - {kind}:
                self.assertFalse(validator.is_valid(self.examples[other]))

    def test_lease_bounds_and_nested_claims(self):
        valid = self.schemas["entitlement-lease"].is_valid
        lease = self.examples["entitlement-lease"]
        grant = lease["modules"][0]
        for seconds in (1, 86400, 259200):
            self.assertTrue(valid(dict(lease, offlineGraceSeconds=seconds)))
        for change in ({"offlineGraceSeconds": 259201}, {"offlineGraceSeconds": -1},
                       {"exp": 1.5}, {"iat": "123"}, {"nbf": -1}, {"modules": []},
                       {"modules": [dict(grant, packageDigest="sha256:12")]},
                       {"modules": [dict(grant, id="../other")]},
                       {"modules": [dict(grant, permissions=["read", "read"])]},
                       {"principal": dict(lease["principal"], admin=True)}):
            self.assertFalse(valid({**lease, **change}), change)

    def test_domain_separation_and_trust_scope(self):
        proof = self.examples["device-proof"]
        for field in ("domain", "nonce", "requestId", "leaseJti"):
            self.assertFalse(self.schemas["device-proof"].is_valid(dict(proof, **{field: ""})))
        policy = self.examples["organization-trust-policy"]
        for change in ({"purpose": "entitlement"}, {"packageKeyIds": []},
                       {"packageKeyIds": ["a", "a"]}, {"permissions": ["admin"]}):
            self.assertFalse(self.schemas["organization-trust-policy"].is_valid({**policy, **change}))

    def test_package_provenance(self):
        sample = self.examples["package-metadata"]
        valid = self.schemas["package-metadata"].is_valid
        for change in ({"sourceCommit": "abc1234"}, {"sdkCommit": "main"}, {"byteLength": -1},
                       {"sbomDigest": "sha256:" + "0"*63}, {"packageDigest": "0"*64}):
            self.assertFalse(valid({**sample, **change}))
        for length in (40, 64):
            self.assertTrue(valid(dict(sample, sourceCommit="a"*length)))


if __name__ == "__main__":
    unittest.main()

import unittest

from check_reader_build_policy import check_policy, load_yaml


class BuildPolicyTest(unittest.TestCase):
    def setUp(self):
        self.config = {
            "strictDepBuilds": True,
            "allowBuilds": {
                "workerd@1.20261201.1": True,
                "workerd@1.20261207.1": True,
                "@scope/native@2.0.0-beta.1": True,
            },
        }
        self.lock = {
            "packages": {
                "workerd@1.20261201.1": {},
                "workerd@1.20261207.1": {},
                "@scope/native@2.0.0-beta.1": {},
            }
        }

    def test_current_exact_versions_pass(self):
        self.assertEqual(check_policy(self.config, self.lock), [])

    def test_peer_qualified_snapshots_use_unqualified_package_identity(self):
        # Lockfile v9 stores peer context in snapshots, not packages.
        config = load_yaml("""
strictDepBuilds: true
allowBuilds:
  sharp@0.35.5: true
""")
        lock = load_yaml("""
lockfileVersion: '9.0'
packages:
  sharp@0.35.5:
    peerDependencies:
      '@types/node': '*'
  '@types/node@26.6.11': {}
snapshots:
  sharp@0.35.5(@types/node@26.6.11):
    dependencies:
      '@types/node': 26.6.11
  '@types/node@26.6.11': {}
""")
        self.assertEqual(check_policy(config, lock), [])

    def test_stale_approval_fails(self):
        self.config["allowBuilds"]["workerd@1.20261123.1"] = True
        self.assertTrue(any("1.20261123.1" in error for error in check_policy(self.config, self.lock)))

    def test_non_exact_approvals_fail(self):
        for selector in ("workerd", "workerd@^1.0.0", "workerd@1.*", "workerd@1.0.0 || 2.0.0", "@scope/*"):
            with self.subTest(selector=selector):
                self.config["allowBuilds"] = {selector: True}
                self.assertTrue(check_policy(self.config, self.lock))

    def test_strict_builds_required(self):
        for value in (False, None, "true"):
            with self.subTest(value=value):
                self.config["strictDepBuilds"] = value
                self.assertTrue(check_policy(self.config, self.lock))
        del self.config["strictDepBuilds"]
        self.assertTrue(check_policy(self.config, self.lock))

    def test_global_permission_cannot_be_enabled(self):
        self.config["dangerouslyAllowAllBuilds"] = True
        self.assertTrue(check_policy(self.config, self.lock))

    def test_legacy_allowlist_rejected(self):
        self.config["onlyBuiltDependencies"] = ["workerd"]
        self.assertTrue(check_policy(self.config, self.lock))

    def test_invalid_decision_rejected(self):
        self.config["allowBuilds"]["workerd@1.20261201.1"] = "true"
        self.assertTrue(check_policy(self.config, self.lock))

    def test_invalid_lockfile_rejected(self):
        self.assertTrue(check_policy(self.config, {"packages": []}))

    def test_yaml_duplicate_keys_rejected(self):
        with self.assertRaises(ValueError):
            load_yaml("strictDepBuilds: true\nstrictDepBuilds: false\n")

    def test_yaml_11_boolean_alias_not_accepted(self):
        config = load_yaml("strictDepBuilds: yes\nallowBuilds: {}\n")
        self.assertTrue(check_policy(config, self.lock))


if __name__ == "__main__":
    unittest.main()

"""Validate reader build approvals before installing any npm dependency."""

import re
import sys
from pathlib import Path

import yaml

EXACT_SELECTOR = re.compile(
    r"(?:@[a-z0-9._-]+/)?[a-z0-9._-]+@"
    r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)"
    r"(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?"
    r"(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?"
)


class PolicyLoader(yaml.SafeLoader):
    """Reject ambiguous duplicate keys and use YAML 1.2 boolean spellings."""

    yaml_implicit_resolvers = {
        key: [(tag, pattern) for tag, pattern in resolvers
              if tag != "tag:yaml.org,2002:bool"]
        for key, resolvers in yaml.SafeLoader.yaml_implicit_resolvers.items()
    }

    def construct_mapping(self, node, deep=False):
        self.flatten_mapping(node)
        result = {}
        for key_node, value_node in node.value:
            key = self.construct_object(key_node, deep=deep)
            if key in result:
                raise ValueError(f"Duplicate YAML key: {key!r}")
            result[key] = self.construct_object(value_node, deep=deep)
        return result


PolicyLoader.add_implicit_resolver(
    "tag:yaml.org,2002:bool", re.compile(r"^(?:true|True|TRUE|false|False|FALSE)$"), list("tTfF")
)


def load_yaml(content):
    return yaml.load(content, Loader=PolicyLoader)


def check_policy(config, lock):
    if not isinstance(config, dict) or not isinstance(lock, dict):
        return ["Expected YAML mappings for pnpm workspace and lockfile."]
    errors = []
    if config.get("strictDepBuilds") is not True:
        errors.append("Set strictDepBuilds: true explicitly.")
    for key in ("dangerouslyAllowAllBuilds", "ignoreScripts"):
        if key in config and config[key] is not False:
            errors.append(f"{key} must be false or absent.")
    for key in ("onlyBuiltDependencies", "onlyBuiltDependenciesFile", "neverBuiltDependencies",
                "ignoredBuiltDependencies", "permissions"):
        if key in config:
            errors.append(f"Use allowBuilds only, not {key}.")
    approvals = config.get("allowBuilds")
    packages = lock.get("packages")
    if not isinstance(approvals, dict) or not isinstance(packages, dict):
        return errors + ["Expected allowBuilds and lockfile packages mappings."]
    for selector, decision in approvals.items():
        if not isinstance(selector, str) or not EXACT_SELECTOR.fullmatch(selector):
            errors.append(f"Use an exact package@version selector: {selector!r}.")
        elif selector not in packages:
            errors.append(f"Remove obsolete allowBuilds entry: {selector}.")
        if type(decision) is not bool:
            errors.append(f"Use a boolean allowBuilds decision for {selector!r}.")
    return errors


def main():
    reader = Path(__file__).resolve().parents[2] / "apps" / "reader"
    try:
        config = load_yaml((reader / "pnpm-workspace.yaml").read_text(encoding="utf-8"))
        lock = load_yaml((reader / "pnpm-lock.yaml").read_text(encoding="utf-8"))
        errors = check_policy(config, lock)
    except (OSError, ValueError, TypeError, yaml.YAMLError) as error:
        errors = [str(error)]
    if errors:
        for error in errors:
            print(error, file=sys.stderr)
        return 1
    print("Reader build policy OK.")
    return 0


if __name__ == "__main__":
    sys.exit(main())

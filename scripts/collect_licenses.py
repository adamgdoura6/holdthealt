"""Writes the licences of every Rust library in the app to one file. Needs only Python itself and cargo.

uv run --no-project scripts/collect_licenses.py dist/HoldTheAlt/licenses/rust-libraries.txt
"""

import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).parent.parent
# Published without their licence text. The second file is for Microsoft's loader, which is part of the -sys library.
MISSING = {
    "webview2-com": ["webview2-com.txt"],
    "webview2-com-macros": ["webview2-com.txt"],
    "webview2-com-sys": ["webview2-com.txt", "webview2-loader.txt"],
}
TARGET = "x86_64-pc-windows-msvc"


def cargo(*arguments: str) -> str:
    return subprocess.run(["cargo", *arguments], check=True, capture_output=True, encoding="utf-8").stdout


def licence(name: str, folder: Path) -> str:
    """The MIT text where the library offers it, else whatever it has, always with any extra notice."""
    if name in MISSING:
        return "\n\n".join((ROOT / "licenses" / f).read_text(encoding="utf-8").strip() for f in MISSING[name])
    files = sorted(f for f in folder.iterdir() if f.name.lower().startswith(("licen", "notice")))
    mit = [f for f in files if "mit" in f.name.lower()]
    extra = [f for f in files if "unicode" in f.name.lower() or f.name.lower().startswith("notice")]
    chosen = dict.fromkeys((mit or files) + extra)
    if not chosen:
        raise SystemExit(f"{folder.name} has no licence file")
    return "\n\n".join(f.read_text(encoding="utf-8").strip() for f in chosen)


def main() -> None:
    tree = cargo("tree", "-p", "holdthealt", "--target", TARGET, "-e", "normal", "--prefix", "none", "--locked")
    used = {tuple(line.split()[:2]) for line in tree.splitlines() if line}
    packages = json.loads(cargo("metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET))["packages"]
    shared: dict[str, list[str]] = {}
    for package in packages:
        if package["source"] and (package["name"], f"v{package['version']}") in used:
            text = licence(package["name"], Path(package["manifest_path"]).parent)
            shared.setdefault(text, []).append(f"{package['name']} {package['version']} ({package['license']})")
    sysroot = subprocess.run(["rustc", "--print", "sysroot"], check=True, capture_output=True, encoding="utf-8").stdout
    standard = Path(sysroot.strip()) / "share/doc/rust/licenses/MIT.txt"
    parts = ["\n".join(names) + "\n\n" + text for text, names in shared.items()]
    parts.append(
        "The Rust standard library (MIT OR Apache-2.0)\nCopyright (c) The Rust Project Contributors\n\n"
        + standard.read_text(encoding="utf-8").strip()
    )
    out = Path(sys.argv[1])
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(("\n\n" + "=" * 80 + "\n\n").join(parts) + "\n", encoding="utf-8")
    print(f"{sum(map(len, shared.values()))} libraries, {len(shared)} different licence texts")


if __name__ == "__main__":
    main()

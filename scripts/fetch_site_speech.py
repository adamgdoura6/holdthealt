"""Downloads what the website needs to recognize speech into site/speech/, and lists the app's languages for it.
Needs only Python itself."""

import hashlib
import json
import re
import urllib.request
from pathlib import Path

COMMIT = "c2e03f26442ab2e4b9e14c3919a85eede2f86d84"
SOURCE = f"https://raw.githubusercontent.com/dkaraush/tinyasr/{COMMIT}"
# Named .bin because some web servers unpack .gz files on the way, and the page does that itself.
FILES = {
    "en-ru-uk.bin": ("models/en-ru-uk.tzf.gz", "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53"),
    "silero-vad.bin": ("models/silero_vad.onnx.gz", "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13"),
    "tinyasr.wasm": ("web/tinyasr.wasm", "feaf674f85b66ff80243397f3c10f103d5eef92ffae277490601ea45af2eb0e7"),
    "tinyasr-relaxed.wasm": (
        "web/tinyasr-relaxed.wasm",
        "02f5b68c069a71596817992adfdfeb1657e979b39fdb9463c48ecbef7acf1e1d",
    ),
}



def languages(root: Path) -> list[dict]:
    """Every language in the app's own list. The page fetches the packs it does not have straight from tinyasr."""
    source = (root / "crates/core/src/languages/packs.rs").read_text(encoding="utf-8")
    found = []
    for name, size, inside in re.findall(r'name: "(.+?)",\s+size: (\d+),.*?languages: &\[(.*?)\],', source, re.DOTALL):
        pack = f"{name}.bin" if f"{name}.bin" in FILES else f"{SOURCE}/models/{name}.tzf.gz"
        for code, language in re.findall(r'\("(.+?)", "(.+?)"\)', inside):
            found.append({"code": code, "name": language, "pack": pack, "size": int(size)})
    if len(found) != source.count('("'):
        raise SystemExit("Some languages in packs.rs could not be read")
    return sorted(found, key=lambda language: language["name"])


def main() -> None:
    root = Path(__file__).parent.parent
    folder = root / "site" / "speech"
    for name, (path, wanted) in FILES.items():
        target = folder / name
        if target.exists() and hashlib.sha256(target.read_bytes()).hexdigest() == wanted:
            continue
        print(f"Downloading {name}")
        with urllib.request.urlopen(f"{SOURCE}/{path}", timeout=60) as response:
            data = response.read()
        if hashlib.sha256(data).hexdigest() != wanted:
            raise SystemExit(f"{name}: the download does not match its checksum")
        target.write_bytes(data)
    listed = json.dumps(languages(root), ensure_ascii=False)
    (folder / "languages.js").write_text(f"const LANGUAGES = {listed};\n", encoding="utf-8")
    (folder / "tinyasr-LICENSE.txt").write_bytes((root / "vendor/tinyasr/LICENSE").read_bytes())
    (folder / "NOTICES.txt").write_bytes((root / "THIRD_PARTY_NOTICES.md").read_bytes())
    print(f"The website is ready in {folder.parent}")


if __name__ == "__main__":
    main()

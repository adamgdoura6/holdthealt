"""Downloads the speech models into models/, checks them and unpacks them. Needs only Python itself."""

import gzip
import hashlib
import urllib.request
from pathlib import Path

COMMIT = "c2e03f26442ab2e4b9e14c3919a85eede2f86d84"
SOURCE = f"https://raw.githubusercontent.com/dkaraush/tinyasr/{COMMIT}/models"
MODELS = {
    "en-ru-uk.tzf": "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53",
    "silero_vad.onnx": "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
}


def main() -> None:
    folder = Path(__file__).parent.parent / "models"
    folder.mkdir(exist_ok=True)
    for name, wanted in MODELS.items():
        packed = folder / f"{name}.gz"
        data = packed.read_bytes() if packed.exists() else b""
        if hashlib.sha256(data).hexdigest() != wanted:
            print(f"Downloading {name}")
            with urllib.request.urlopen(f"{SOURCE}/{name}.gz", timeout=60) as response:
                data = response.read()
            if hashlib.sha256(data).hexdigest() != wanted:
                raise SystemExit(f"{name}: the download does not match its checksum")
            packed.write_bytes(data)
        (folder / name).write_bytes(gzip.decompress(data))
    print(f"Models are in {folder}")


if __name__ == "__main__":
    main()

import base64
import hashlib
import json
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).parents[1]
LAUNCHER = ROOT / "packaging/launcher"
MANIFEST = json.loads((LAUNCHER / "package.json").read_text())
REPOSITORY = MANIFEST["repository"]["url"].removeprefix("git+").removesuffix(".git")

TARGETS = [
    ("aarch64-apple-darwin", "darwin-arm64", "flong.node", "macosx_11_0_arm64"),
    ("x86_64-apple-darwin", "darwin-x64", "flong.node", "macosx_10_12_x86_64"),
    ("aarch64-unknown-linux-gnu", "linux-arm64", "flong.node", "manylinux_2_17_aarch64"),
    ("aarch64-unknown-linux-musl", "linux-arm64", "musl.node", "musllinux_1_2_aarch64"),
    ("x86_64-unknown-linux-gnu", "linux-x64", "flong.node", "manylinux_2_17_x86_64"),
    ("x86_64-unknown-linux-musl", "linux-x64", "musl.node", "musllinux_1_2_x86_64"),
]


def npm_package(root: Path, manifest: dict[str, object]) -> None:
    root.mkdir(parents=True, exist_ok=True)
    shutil.copy(ROOT / "LICENSE", root)
    (root / "package.json").write_text(json.dumps(manifest, indent=2) + "\n")


def launcher(version: str, out: Path) -> None:
    platforms = [f"@holon-sh/flong-{platform}" for _, platform, _, _ in TARGETS]
    npm_package(out / "flong", MANIFEST | {"version": version, "optionalDependencies": dict.fromkeys(platforms, version)})
    shutil.copy(LAUNCHER / "flong.js", out / "flong")
    tooling = ROOT / "tooling/node_modules"
    tsc = [tooling / ".bin/tsc", "--strict", "--declaration", "--module", "nodenext", "--target", "es2022"]
    subprocess.run([*tsc, "--typeRoots", tooling / "@types", "--types", "node", "--outDir", out / "flong", LAUNCHER / "index.ts"], check=True)


def platform_package(binary: Path, library: Path, version: str, platform: str, addon: str, out: Path) -> None:
    name = f"flong-{platform}"
    system, cpu = platform.split("-")
    shared = {key: MANIFEST[key] for key in ("description", "repository", "license")}
    npm_package(out / name, shared | {"name": f"@holon-sh/{name}", "version": version, "os": [system], "cpu": [cpu]})
    shutil.copy(binary, out / name / "flong")
    (out / name / "flong").chmod(0o755)
    shutil.copy(library, out / name / addon)


def wheel(binary: Path, library: Path, version: str, tag: str, out: Path) -> None:
    version = version.replace("-dev.", ".dev")
    info = f"flong-{version}.dist-info"
    files = {
        "flong/__init__.py": (ROOT / "packaging/python/__init__.py").read_bytes(),
        "flong/libflong.so": library.read_bytes(),
        "flong/py.typed": b"",
        f"flong-{version}.data/scripts/flong": binary.read_bytes(),
        f"{info}/licenses/LICENSE": (ROOT / "LICENSE").read_bytes(),
        f"{info}/METADATA": f"Metadata-Version: 2.4\nName: flong\nVersion: {version}\nSummary: {MANIFEST['description']}\nLicense-Expression: {MANIFEST['license']}\nLicense-File: LICENSE\nProject-URL: Repository, {REPOSITORY}\n".encode(),
        f"{info}/WHEEL": f"Wheel-Version: 1.0\nGenerator: flong\nRoot-Is-Purelib: false\nTag: py3-none-{tag}\n".encode(),
    }
    record = "".join(
        f"{path},sha256={base64.urlsafe_b64encode(hashlib.sha256(data).digest()).rstrip(b'=').decode()},{len(data)}\n"
        for path, data in files.items()
    )
    files[f"{info}/RECORD"] = f"{record}{info}/RECORD,,\n".encode()
    with zipfile.ZipFile(out / f"flong-{version}-py3-none-{tag}.whl", "w") as archive:
        for path, data in files.items():
            member = zipfile.ZipInfo(path)
            member.external_attr = (0o100755 if path.endswith("/flong") else 0o100644) << 16
            archive.writestr(member, data, zipfile.ZIP_DEFLATED)


version, binaries, out = sys.argv[1].removeprefix("v"), Path(sys.argv[2]), Path(sys.argv[3])
launcher(version, out)
for target, platform, addon, tag in TARGETS:
    binary = binaries / f"flong-{target.replace('-gnu', '-musl')}"
    library = binaries / f"libflong-{target}.so"
    platform_package(binary, library, version, platform, addon, out)
    wheel(binary, library, version, tag, out)

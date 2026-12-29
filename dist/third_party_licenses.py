#!/usr/bin/env python3
"""Collects the licenses of everything built into the macOS app.

Usage: third_party_licenses.py <target folder>

Run by make-bundle.sh after the build. It stops with an error when it finds no
license text for a library, rather than leaving a gap.
"""

import json
import pathlib
import re
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGET = "aarch64-apple-darwin"
RULE = "=" * 78

# Packages published without a license file, and where their text comes from.
# All others without a file must allow Apache 2.0, whose text is always the same.
OBJC2 = "dist/licenses/objc2-MIT.txt"
SUPPLIED = {
    "block2": OBJC2,
    "objc-sys": OBJC2,
    "objc2": OBJC2,
    "objc2-app-kit": OBJC2,
    "objc2-encode": OBJC2,
    "objc2-foundation": OBJC2,
    "dispatch": "dist/licenses/dispatch-MIT.txt",
}

LICENSE_NAME = re.compile(r"^(licen[sc]e|copying|copyright|unlicense|notice)", re.I)

# Code by others inside the Manifold sources, under its own terms.
MANIFOLD_PARTS = ["svd.h", "disjoint_sets.h", "math.h"]


def run(*command):
    return subprocess.run(
        command, cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True
    ).stdout


def read(path):
    return path.read_text(encoding="utf-8", errors="replace").strip()


def license_files(folder):
    found = []
    for entry in sorted(folder.iterdir()):
        if LICENSE_NAME.match(entry.name) and entry.suffix != ".rs":
            if entry.is_dir():
                found += [file for file in sorted(entry.rglob("*")) if file.is_file()]
            else:
                found.append(entry)
    # Bundled code of others, such as the C sources of zstd, brings its own.
    for file in sorted(folder.rglob("LICENSE*")):
        if file.is_file() and file not in found:
            found.append(file)
    return found


def leading_comment(path):
    lines = []
    for line in read(path).splitlines():
        if not line.startswith(("//", "/*", " *")) and line.strip():
            break
        lines.append(line)
    return "\n".join(lines).strip()


def rust_packages():
    """Name, version, license and texts of every crate in the app."""
    tree = run(
        "cargo", "tree", "-p", "gb-app", "--target", TARGET,
        "-e", "normal", "--prefix", "none", "-f", "{p}",
    )
    used = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    metadata = json.loads(
        run("cargo", "metadata", "--format-version", "1", "--filter-platform", TARGET)
    )
    apache = read(ROOT / "LICENSE-APACHE")
    result = []
    for package in metadata["packages"]:
        name, version = package["name"], package["version"]
        if (name, f"v{version}") not in used or package["source"] is None:
            continue
        folder = pathlib.Path(package["manifest_path"]).parent
        texts = [read(file) for file in license_files(folder)]
        if name == "epaint_default_fonts":
            texts += [read(file) for file in sorted((folder / "fonts").glob("*.txt"))]
        terms = package["license"] or ""
        if not license_files(folder):
            if name in SUPPLIED:
                texts.append(read(ROOT / SUPPLIED[name]))
            elif "Apache-2.0" in terms:
                texts.append(apache)
            else:
                sys.exit(f"Kein Lizenztext für {name} {version} ({terms})")
        result.append((f"{name} {version}", terms, texts))
    return sorted(result)


def native_parts():
    """The C++ libraries behind the geometry kernel."""
    out = None
    messages = run(
        "cargo", "build", "--release", "-p", "gb-app", "--message-format", "json"
    )
    for line in messages.splitlines():
        message = json.loads(line)
        if message["reason"] == "build-script-executed" and "manifold-csg-sys" in message["package_id"]:
            out = pathlib.Path(message["out_dir"])
    if out is None:
        sys.exit("Der Ordner des Geometriekerns wurde nicht gefunden")
    source = out / "manifold-src"
    parts = out / "build" / "_deps"
    tbb = parts / "tbb-src"
    result = [
        ("Manifold", "Apache-2.0", [read(source / "LICENSE")]),
        ("Clipper2", "BSL-1.0", [read(parts / "clipper2-src" / "LICENSE")]),
        (
            "oneTBB",
            "Apache-2.0",
            [read(tbb / "LICENSE.txt"), read(tbb / "third-party-programs.txt")],
        ),
    ]
    for name in MANIFOLD_PARTS:
        files = [
            file
            for folder in ("src", "include")
            for file in (source / folder).rglob(name)
        ]
        if len(files) != 1:
            sys.exit(f"{name} im Geometriekern nicht eindeutig gefunden: {files}")
        result.append((f"Manifold, {name}", "see text", [leading_comment(files[0])]))
    return result


def main():
    target = pathlib.Path(sys.argv[1])
    target.mkdir(parents=True, exist_ok=True)
    for name in ("LICENSE-MIT", "LICENSE-APACHE"):
        shutil.copyfile(ROOT / name, target / f"Mr.3D {name}.txt")

    standard = pathlib.Path(run("rustc", "--print", "sysroot").strip())
    shutil.copyfile(
        standard / "share/doc/rust/COPYRIGHT-library.html",
        target / "Rust standard library.html",
    )

    parts = native_parts() + rust_packages()
    # Many libraries share a text word for word; each is printed once.
    texts, users = {}, {}
    for name, _, own in parts:
        for text in own:
            key = " ".join(text.split())
            texts.setdefault(key, text)
            if name not in users.setdefault(key, []):
                users[key].append(name)

    lines = [
        "Mr.3D contains the following libraries. Where a license offers a choice,",
        "any of the texts below may be used. The license of Mr.3D itself and that",
        "of the Rust standard library are in the files next to this one.",
        "",
    ]
    lines += [f"{name}: {terms}" for name, terms, _ in parts]
    for key, text in texts.items():
        lines += ["", RULE, "Applies to: " + ", ".join(users[key]), RULE, "", text]
    (target / "Libraries.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"{len(parts)} Bibliotheken, {len(texts)} verschiedene Texte")


if __name__ == "__main__":
    main()

#!/usr/bin/env bash
# Build llmlint-test's release archive and wheel for one Rust target, natively,
# from one compiled binary: release-llmlint-test.yml's `darwin` job runs it on
# the Apple Silicon runner, and the llmlint-test-packaging journey runs it for
# the host. The other targets' archives come from taiki-e's upload action and
# their wheels from maturin-action, as release.yml builds llmlint's.
#
#   bash llmlint-test/release/package.sh OUT TARGET
#
# Writes OUT/<tag>-<target>.tar.gz (llmlint-test, README.md, LICENSE,
# CHANGELOG.md at its root, as the upload action packs them), its .sha256, and
# the llmlint-test-cli wheel, after checking the wheel and the archive carry the
# same binary and the wheel the manifest's name, version and dependencies.
# GITHUB_REF_NAME must be the release tag, llmlint-test-v<Cargo.toml version>.
# Run from the repository root, with maturin (llmlint-test/pyproject.toml's
# build backend) and Python 3.11+ installed.
set -euo pipefail
command -v python3 >/dev/null 2>&1 || {
  echo 'llmlint-test package: Python 3 is missing; install Python 3.11 or newer and rerun' >&2
  exit 1
}
# tomllib, which the script below reads the manifests with, is 3.11's.
python3 -c 'import sys; sys.exit(sys.version_info < (3, 11))' || {
  echo "llmlint-test package: python3 is $(python3 -V 2>&1), older than the 3.11 this needs; install Python 3.11 or newer and rerun" >&2
  exit 1
}
exec python3 - "$@" <<'PY'
import email, hashlib, json, os, pathlib, re, shutil, subprocess, sys, tarfile, tempfile, tomllib, zipfile

def fail(message):
    sys.exit(f'llmlint-test package: {message}')

REQUIRES = {'cargo': 'the toolchain rust-toolchain.toml pins (rustup)', 'maturin': 'maturin within llmlint-test/pyproject.toml\'s build-system pin (pip install maturin)'}

def run(command, what):
    try:
        done = subprocess.run(command, capture_output=True, text=True)
    except FileNotFoundError:
        fail(f'{command[0]} is not installed; install {REQUIRES[command[0]]} and rerun')
    if done.returncode != 0:
        sys.stderr.write(done.stdout + done.stderr)
        fail(f'{what} failed (above); fix it and rerun')
    return done.stdout

def main():
    if len(sys.argv) != 3 or sys.argv[1].startswith('-'):
        fail('usage: bash llmlint-test/release/package.sh OUT TARGET (OUT a path not starting with -)')
    out, target = pathlib.Path(sys.argv[1]).resolve(), sys.argv[2]
    if target not in ['aarch64-apple-darwin', 'x86_64-unknown-linux-gnu', 'aarch64-unknown-linux-gnu']:
        fail(f'unsupported target {target}; use aarch64-apple-darwin or x86_64/aarch64-unknown-linux-gnu')
    package = pathlib.Path('llmlint-test')
    if not (package / 'Cargo.toml').is_file():
        fail('no llmlint-test/Cargo.toml here; run from the repository root')
    version = tomllib.loads((package / 'Cargo.toml').read_text())['package']['version']
    project = tomllib.loads((package / 'pyproject.toml').read_text())['project']
    tag = os.environ.get('GITHUB_REF_NAME', '')
    if tag != f'llmlint-test-v{version}':
        fail(f'GITHUB_REF_NAME is {tag!r}, not the release tag llmlint-test-v{version}; set it to that tag')
    out.mkdir(parents=True, exist_ok=True)

    metadata = json.loads(run(['cargo', 'metadata', '--manifest-path', str(package / 'Cargo.toml'), '--format-version', '1', '--no-deps', '--locked'], 'cargo metadata'))
    with tempfile.TemporaryDirectory() as scratch:
        scratch = pathlib.Path(scratch)
        build = ['maturin', 'build', '--release', '--locked', '--manifest-path', str(package / 'Cargo.toml'), '--target', target, '--out', str(scratch / 'wheel')]
        if target.endswith('linux-gnu'):
            # A local build: the PyPI wheels come from maturin-action's manylinux containers.
            build += ['--compatibility', 'linux']
        # The backend owns Cargo-to-PEP-440 normalization, prerelease spelling
        # included (as scripts/release-packages.sh does for llmlint): the wheel
        # must declare the version it writes for this manifest.
        run(['maturin', 'pep517', 'write-dist-info', '--locked', '--manifest-path', str(package / 'Cargo.toml'), '--target', target, '--metadata-directory', str(scratch / 'expected')], f'maturin pep517 write-dist-info for {target}')
        expected = [p for p in (scratch / 'expected').glob('*.dist-info/METADATA')]
        if len(expected) != 1:
            fail(f'maturin wrote {len(expected)} METADATA for llmlint-test/Cargo.toml, not one; install a maturin within the build-system pin in llmlint-test/pyproject.toml and rerun')
        expected = email.message_from_bytes(expected[0].read_bytes())['Version']
        run(build, f'maturin build for {target}')
        binary = pathlib.Path(metadata['target_directory']) / target / 'release' / 'llmlint-test'
        wheels = list((scratch / 'wheel').glob('*.whl'))
        if len(wheels) != 1:
            fail(f'maturin left {len(wheels)} wheels, not one; check llmlint-test/pyproject.toml builds one binary wheel ([tool.maturin] bindings = "bin") and rerun')
        wheel = wheels[0]
        compiled = binary.read_bytes()

        stem = f'{tag}-{target}'
        archive = out / f'{stem}.tar.gz'
        members = {'llmlint-test': binary, 'README.md': package / 'README.md', 'LICENSE': pathlib.Path('LICENSE'), 'CHANGELOG.md': package / 'CHANGELOG.md'}
        with tarfile.open(archive, 'w:gz') as packed:
            for name, source in members.items():
                info = packed.gettarinfo(str(source), arcname=name)
                info.uid = info.gid = 0
                info.uname = info.gname = ''
                with open(source, 'rb') as data:
                    packed.addfile(info, data)
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        (out / f'{stem}.sha256').write_text(f'{digest}  {archive.name}\n')

        normalize = lambda name: re.sub(r'[-_.]+', '_', name).lower()
        with zipfile.ZipFile(wheel) as z:
            scripts = [p for p in z.namelist() if p.endswith('.data/scripts/llmlint-test')]
            if len(scripts) != 1:
                fail(f'the wheel must install exactly one llmlint-test executable, found {scripts}; check pyproject.toml\'s [tool.maturin] bindings = "bin" and the [[bin]] name in llmlint-test/Cargo.toml')
            payload = z.read(scripts[0])
            meta_paths = [p for p in z.namelist() if p.endswith('.dist-info/METADATA')]
            if len(meta_paths) != 1:
                fail(f'the wheel must hold one METADATA, found {meta_paths}; install a maturin within the build-system pin in llmlint-test/pyproject.toml and rerun')
            meta = email.message_from_bytes(z.read(meta_paths[0]))
        if meta['Name'] != project['name']:
            fail(f'the wheel is {meta["Name"]}, not {project["name"]}; make [project] name in llmlint-test/pyproject.toml the published name')
        if normalize(wheel.name.split('-')[0]) != normalize(project['name']):
            fail(f'the wheel file {wheel.name} does not name {project["name"]}; make [project] name in llmlint-test/pyproject.toml the published name')
        if meta['Version'] != expected or wheel.name.split('-')[1] != expected:
            fail(f'the wheel {wheel.name} declares version {meta["Version"]}, not {expected}, maturin\'s spelling of llmlint-test/Cargo.toml\'s {version}; rebuild from a clean OUT and target directory, so the wheel is built from this manifest')
        strip = lambda r: r.replace(' ', '').replace('(', '').replace(')', '')
        if sorted(map(strip, meta.get_all('Requires-Dist', []))) != sorted(map(strip, project['dependencies'])):
            fail(f'the wheel requires {meta.get_all("Requires-Dist", [])}, not pyproject.toml\'s {project["dependencies"]}; rebuild from a clean OUT and target directory, so the wheel is built from this pyproject.toml')
        with tarfile.open(archive) as packed:
            archived = packed.extractfile('llmlint-test').read()
        if not (compiled == payload == archived):
            fail('the archive and the wheel do not carry the one compiled binary; remove target/<target>/release/llmlint-test and rerun, so maturin and the archive read one build')
        shutil.copy(wheel, out / wheel.name)


try:
    main()
except OSError as e:
    # A read of the checkout or a write under OUT failed: name the path.
    fail(f'{e.strerror or e} at {e.filename or "OUT"}; check the checkout is complete and OUT is writable, then rerun')
PY

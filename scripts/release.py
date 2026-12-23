#!/usr/bin/env python3
"""Build, sign and notarize Declutter, then prepare the local website download."""

import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile


def run(*args, capture=False):
    result = subprocess.run([str(arg) for arg in args], check=True,
                            stdout=subprocess.PIPE if capture else None, text=capture)
    return result.stdout if capture else None


def validate_credentials(identity, profile):
    match = re.fullmatch(r'Developer ID Application: .+ \(([A-Z0-9]{10})\)', identity)
    if not match or any(word in identity for word in ('YOUR_', 'Existing Developer', 'TEAMID')):
        raise ValueError('Set SIGN_IDENTITY to your existing Developer ID Application identity in release.env.')
    if not profile or any(word in profile for word in ('YOUR_', 'EXAMPLE')):
        raise ValueError('Set NOTARY_PROFILE to a verified existing Keychain profile in release.env.')
    identities = run('security', 'find-identity', '-v', '-p', 'codesigning', capture=True)
    if f'"{identity}"' not in identities:
        raise RuntimeError('The configured identity is not currently available in the signing Keychain.')
    return match.group(1)


def notarize(dmg, profile):
    report = dmg.parent / 'dmg-submission.json'
    with report.open('w') as output:
        result = subprocess.run(['xcrun', 'notarytool', 'submit', str(dmg), '--keychain-profile', profile,
                                 '--wait', '--output-format', 'json'], stdout=output)
    try:
        response = json.loads(report.read_text())
    except ValueError as error:
        raise RuntimeError(f'No valid notarization response. See {report}') from error
    if result.returncode != 0 or response.get('status') != 'Accepted':
        if response.get('id'):
            subprocess.run(['xcrun', 'notarytool', 'log', response['id'], str(dmg.parent / 'dmg-notary-log.json'),
                            '--keychain-profile', profile], check=False)
        raise RuntimeError(f'DMG notarization did not return Accepted. See {report}')
    run('xcrun', 'stapler', 'staple', dmg)


def publish_release(repo, dmg, checksum, version, build):
    """Publish a validated candidate locally; keep backups outside the website."""
    website = repo / 'web-page'
    website.mkdir(exist_ok=True)
    target = website / 'Declutter.dmg'
    if target.exists():
        backups = repo / '.build/dmg-backups'
        backups.mkdir(parents=True, exist_ok=True)
        stamp = datetime.datetime.now().strftime('%Y-%m-%d-%H-%M-%S-%f')
        shutil.copy2(target, backups / f'Declutter-{stamp}.dmg')
        for name in ('Declutter.dmg.sha256', 'release.json'):
            if (website / name).is_file():
                shutil.copy2(website / name, backups / f'{stamp}-{name}')
    with tempfile.TemporaryDirectory(prefix='.release-', dir=website) as temporary:
        prepared = Path(temporary)
        shutil.copy2(dmg, prepared / target.name)
        (prepared / 'Declutter.dmg.sha256').write_text(checksum + '  Declutter.dmg\n')
        (prepared / 'release.json').write_text(json.dumps({
            'version': version, 'build': build, 'file': 'Declutter.dmg',
            'sha256': checksum, 'bytes': dmg.stat().st_size,
            'prepared': datetime.datetime.now(datetime.timezone.utc).isoformat(),
        }, indent=2) + '\n')
        # All candidate files are prepared before replacing the old download.
        for name in (target.name, 'Declutter.dmg.sha256', 'release.json'):
            os.replace(prepared / name, website / name)
    return target


def uuid(path):
    output = run('xcrun', 'dwarfdump', '--uuid', path, capture=True)
    return output.partition(' (')[0]


def build_app(staging):
    app = staging / 'Declutter.app'
    run('make', '-C', 'macos', 'app', f'APP={app}', 'SWIFT_EXTRA_FLAGS=-g')
    info = plistlib.loads((app / 'Contents/Info.plist').read_bytes())
    version = info['CFBundleShortVersionString']
    build = info['CFBundleVersion']
    if not re.fullmatch(r'\d+\.\d+\.\d+', version) or not re.fullmatch(r'[1-9]\d*', build):
        raise RuntimeError('Expected a three-part version and positive build number in macos/Info.plist.')
    binary = app / 'Contents/MacOS/Declutter'
    run('xcrun', 'lipo', binary, '-verify_arch', 'arm64')
    # swiftc -g creates the dSYM before removing its temporary object files.
    symbols = staging / 'Declutter.app.dSYM'
    binary.with_suffix('.dSYM').rename(symbols)
    binary_id = uuid(binary)
    if not binary_id or binary_id != uuid(symbols):
        raise RuntimeError('Debug symbols do not match the release executable.')
    run('xcrun', 'strip', '-S', '-x', binary)
    return app, version, build


def sign_app(app, identity, team):
    run('codesign', '--force', '--options', 'runtime', '--timestamp', '--sign', identity, app)
    run('codesign', '--verify', '--deep', '--strict', '--verbose=2', app)
    metadata = subprocess.run(['codesign', '-d', '--verbose=4', str(app)], capture_output=True, text=True, check=True)
    if f'TeamIdentifier={team}' not in metadata.stderr:
        raise RuntimeError('Signed app TeamIdentifier does not match the selected identity.')
    entitlements = subprocess.run(['codesign', '-d', '--entitlements', ':-', str(app)], capture_output=True, check=True).stdout
    if entitlements.strip() and plistlib.loads(entitlements).get('com.apple.security.get-task-allow', False):
        raise RuntimeError('Release app has the debug get-task-allow entitlement.')


def create_dmg(app, version, build, identity):
    dmg = app.parent / f'Declutter-{version}-{build}.dmg'
    run('bash', 'scripts/create_dmg.sh', app, dmg)
    run('codesign', '--force', '--timestamp', '--sign', identity, dmg)
    return dmg


def verify_dmg(dmg):
    run('xcrun', 'stapler', 'validate', dmg)
    run('codesign', '--verify', '--verbose=2', dmg)
    run('spctl', '--assess', '--type', 'open', '--context', 'context:primary-signature', '--verbose=2', dmg)
    run('hdiutil', 'verify', dmg)
    digest = hashlib.sha256()
    with dmg.open('rb') as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b''):
            digest.update(chunk)
    checksum = digest.hexdigest()
    (dmg.parent / 'sha256.txt').write_text(checksum + '  ' + dmg.name + '\n')
    return checksum


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--identity', default='')
    parser.add_argument('--profile', default='')
    args = parser.parse_args()
    team = validate_credentials(args.identity, args.profile)
    repo = Path(__file__).resolve().parent.parent
    os.chdir(repo)
    release_root = repo / '.build/release'
    release_root.mkdir(parents=True, exist_ok=True)
    staging = Path(tempfile.mkdtemp(prefix='run-', dir=release_root))
    print(f'Release evidence: {staging}', flush=True)
    app, version, build = build_app(staging)
    sign_app(app, args.identity, team)
    dmg = create_dmg(app, version, build, args.identity)
    notarize(dmg, args.profile)
    checksum = verify_dmg(dmg)
    target = publish_release(repo, dmg, checksum, version, build)
    print(f'Validated local release: {target}\nSHA-256: {checksum}\nReady to upload web-page/.')


if __name__ == '__main__':
    try:
        main()
    except (ValueError, RuntimeError, subprocess.CalledProcessError, OSError, EOFError) as error:
        print(f'Release failed: {error}', file=sys.stderr)
        sys.exit(1)

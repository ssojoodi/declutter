#!/usr/bin/env python3
# Test local DMG, checksum, and manifest replacement, including backup behavior.
# Run by make check-release, or directly with python3 scripts/check_release_publication.py.
# Uses temporary files without signing credentials or real release changes. Not packaged with Declutter.

import hashlib
import json
from pathlib import Path
import runpy
import tempfile

publish = runpy.run_path(str(Path(__file__).with_name('release.py')))['publish_release']
with tempfile.TemporaryDirectory() as temporary:
    repo = Path(temporary)
    dmg = repo / 'candidate.dmg'
    dmg.write_bytes(b'first validated candidate')
    checksum = hashlib.sha256(dmg.read_bytes()).hexdigest()
    target = publish(repo, dmg, checksum, '2026.10.3', '2')
    assert target == repo / 'web-page/Declutter.dmg'
    assert target.read_bytes() == dmg.read_bytes()
    assert json.loads((target.parent / 'release.json').read_text())['sha256'] == checksum
    dmg.write_bytes(b'second validated candidate')
    checksum = hashlib.sha256(dmg.read_bytes()).hexdigest()
    publish(repo, dmg, checksum, '2026.10.4', '3')
    backups = list((repo / '.build/dmg-backups').glob('*.dmg'))
    assert len(backups) == 1 and backups[0].read_bytes() == b'first validated candidate'
    assert target.read_bytes() == dmg.read_bytes()
    assert (target.parent / 'Declutter.dmg.sha256').read_text() == checksum + '  Declutter.dmg\n'
    metadata = json.loads((target.parent / 'release.json').read_text())
    assert metadata['version'] == '2026.10.4' and metadata['build'] == '3'
    previous_manifest = (target.parent / 'release.json').read_bytes()
    # A missing candidate must never replace the working artifact or metadata.
    dmg.unlink()
    try:
        publish(repo, dmg, 'a' * 64, '2026.10.5', '4')
    except FileNotFoundError:
        pass
    else:
        raise AssertionError('Missing candidate was accepted')
    assert target.read_bytes() == b'second validated candidate'
    assert (target.parent / 'release.json').read_bytes() == previous_manifest
    assert not list(target.parent.glob('.release-*'))
print('PASS: web-page publication, timestamped backups, checksum/metadata and failed-copy preservation.')

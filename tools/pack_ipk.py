#!/usr/bin/env python3
"""Packs a webOS app folder (with its appinfo.json) into an .ipk, the way ares-package does, with no Node.

    python3 -I tools/pack_ipk.py <app folder> <out dir>

Prints the .ipk path. An .ipk is an ar archive of debian-binary, control.tar.gz and data.tar.gz; data holds the app under
usr/palm/applications/<id>/ and a packageinfo.json under usr/palm/packages/<id>/.
"""
import io
import json
import os
import sys
import tarfile
import time


def tar_gz(add) -> bytes:
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode='w:gz', format=tarfile.GNU_FORMAT) as tar:
        add(tar)
    return buf.getvalue()


def dir_entry(tar, name):
    info = tarfile.TarInfo(name)
    info.type = tarfile.DIRTYPE
    info.mode = 0o755
    info.mtime = int(time.time())
    tar.addfile(info)


def file_entry(tar, name, data: bytes, mode=0o644):
    info = tarfile.TarInfo(name)
    info.size = len(data)
    info.mode = mode
    info.mtime = int(time.time())
    tar.addfile(info, io.BytesIO(data))


def ar(members) -> bytes:
    out = [b'!<arch>\n']
    for name, data in members:
        head = f'{name + "/":<16}{int(time.time()):<12}{0:<6}{0:<6}{100644:<8}{len(data):<10}`\n'.encode()
        out.append(head + data + (b'\n' if len(data) % 2 else b''))
    return b''.join(out)


def main():
    src, out_dir = sys.argv[1], sys.argv[2]
    info = json.load(open(os.path.join(src, 'appinfo.json')))
    app_id, version = info['id'], info['version']
    app_root = f'usr/palm/applications/{app_id}'
    pkg_root = f'usr/palm/packages/{app_id}'
    size = 0

    def add_data(tar):
        nonlocal size
        for d in ['usr', 'usr/palm', 'usr/palm/applications', 'usr/palm/packages', app_root, pkg_root]:
            dir_entry(tar, d + '/')
        pkginfo = json.dumps({'app': app_id, 'id': app_id, 'loc_name': info.get('title', app_id), 'package_format_version': 2,
                              'vendor': info.get('vendor', ''), 'version': version}, indent=2).encode()
        file_entry(tar, pkg_root + '/packageinfo.json', pkginfo)
        for here, dirs, files in os.walk(src):
            dirs.sort()
            rel = os.path.relpath(here, src)
            base = app_root if rel == '.' else f'{app_root}/{rel}'
            if rel != '.':
                dir_entry(tar, base + '/')
            for f in sorted(files):
                path = os.path.join(here, f)
                data = open(path, 'rb').read()
                size += len(data)
                file_entry(tar, f'{base}/{f}', data, 0o755 if os.access(path, os.X_OK) else 0o644)

    data = tar_gz(add_data)
    control = (f'Package: {app_id}\nVersion: {version}\nSection: misc\nPriority: optional\nArchitecture: arm\n'
               f'Installed-Size: {size}\nMaintainer: N/A <nobody@example.com>\nDescription: This is a webOS application.\n'
               'webOS-Package-Format-Version: 2\nwebOS-Packager-Version: x.y.x\n\n').encode()
    ctl = tar_gz(lambda tar: file_entry(tar, 'control', control))
    os.makedirs(out_dir, exist_ok=True)
    out = os.path.join(out_dir, f'{app_id}_{version}_arm.ipk')
    with open(out, 'wb') as f:
        f.write(ar([('debian-binary', b'2.0\n'), ('control.tar.gz', ctl), ('data.tar.gz', data)]))
    print(out)


if __name__ == '__main__':
    main()

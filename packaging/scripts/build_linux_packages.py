#!/usr/bin/env python3
"""Build Linux deb/rpm package artifacts from Acta's staged AppDir.

The builders are deliberately stdlib-only and host-neutral: no dpkg, rpm,
cpio, download, signing, upload, or Linux host is required. The deb writer
implements the ar/control.tar/data.tar format directly. The rpm writer emits
an unsigned legacy-compatible RPM v4-shaped lead/header/newc-gzip payload.
"""
from __future__ import annotations

import argparse
import gzip
import hashlib
import os
import posixpath
from pathlib import Path
import stat
import struct
import sys
import tarfile
from dataclasses import dataclass
from io import BytesIO

DEBIAN_BINARY = b"2.0\n"
RPM_MAGIC = b"\xed\xab\xee\xdb"
RPM_HEADER_MAGIC = b"\x8e\xad\xe8\x01\x00\x00\x00\x00"

RPM_INT16 = 3
RPM_INT32 = 4
RPM_INT64 = 5
RPM_STRING = 6
RPM_BIN = 7
RPM_STRING_ARRAY = 8
RPM_I18NSTRING = 9

# Main RPM header tags used here. Numeric values are stable rpm format ABI.
RPMTAG_HEADERI18NTABLE = 100
RPMTAG_NAME = 1000
RPMTAG_VERSION = 1001
RPMTAG_RELEASE = 1002
RPMTAG_SUMMARY = 1004
RPMTAG_DESCRIPTION = 1005
RPMTAG_BUILDTIME = 1006
RPMTAG_BUILDHOST = 1007
RPMTAG_SIZE = 1009
RPMTAG_LICENSE = 1014
RPMTAG_PACKAGER = 1015
RPMTAG_GROUP = 1016
RPMTAG_URL = 1020
RPMTAG_OS = 1021
RPMTAG_ARCH = 1022
RPMTAG_FILESIZES = 1028
RPMTAG_FILEMODES = 1030
RPMTAG_FILERDEVS = 1033
RPMTAG_FILEMTIMES = 1034
RPMTAG_FILEDIGESTS = 1035
RPMTAG_FILELINKTOS = 1036
RPMTAG_FILEFLAGS = 1037
RPMTAG_FILEUSERNAME = 1039
RPMTAG_FILEGROUPNAME = 1040
RPMTAG_ARCHIVESIZE = 1046
RPMTAG_REQUIRENAME = 1049
RPMTAG_REQUIREVERSION = 1050
RPMTAG_REQUIREFLAGS = 1048
RPMTAG_RPMVERSION = 1064
RPMTAG_FILEDEVICES = 1095
RPMTAG_FILEINODES = 1096
RPMTAG_FILELANGS = 1097
RPMTAG_PROVIDENAME = 1047
RPMTAG_PROVIDEFLAGS = 1112
RPMTAG_PROVIDEVERSION = 1113
RPMTAG_DIRINDEXES = 1116
RPMTAG_BASENAMES = 1117
RPMTAG_DIRNAMES = 1118
RPMTAG_PAYLOADFORMAT = 1124
RPMTAG_PAYLOADCOMPRESSOR = 1125
RPMTAG_PAYLOADFLAGS = 1126
RPMTAG_FILEDIGESTALGO = 5011
RPMTAG_PAYLOADSHA256 = 5092
RPMTAG_PAYLOADSHA256ALT = 5097

# Signature tags. SHA1/SHA256 are header digests; MD5 is header+payload.
RPMSIGTAG_SHA256 = 273
RPMSIGTAG_SHA1 = 269
RPMSIGTAG_SIZE = 1000
RPMSIGTAG_MD5 = 1004
RPMSIGTAG_PAYLOADSIZE = 1007

RPM_HASH_SHA256 = 8
RPMSENSE_LESS = 2
RPMSENSE_EQUAL = 8


@dataclass(frozen=True)
class PackageEntry:
    target: str
    kind: str  # file, dir, symlink
    mode: int
    data: bytes = b""
    linkname: str = ""

    @property
    def installed_size(self) -> int:
        if self.kind == "file":
            return len(self.data)
        if self.kind == "symlink":
            return len(self.linkname.encode("utf-8"))
        return 0


def normalize_release_version(version: str) -> str:
    version = version.strip()
    if version.startswith("v"):
        version = version[1:]
    if version.endswith("-research"):
        version = version[: -len("-research")]
    if not version or any(ch.isspace() for ch in version):
        raise ValueError(f"invalid package version: {version!r}")
    return version


def rpm_version(version: str) -> str:
    # RPM versions may not contain '-'. ActivityWatch development labels use
    # .dev-<hash>; make the hyphen a dot while preserving numeric ordering.
    return version.replace("-", ".")


def deb_arch(arch: str) -> str:
    return {
        "x86_64": "amd64",
        "aarch64": "arm64",
        "arm64": "arm64",
        "armv7": "armhf",
        "i686": "i386",
        "riscv64": "riscv64",
    }.get(arch, arch)


def rpm_arch(arch: str) -> str:
    return {
        "arm64": "aarch64",
        "amd64": "x86_64",
        "i386": "i686",
        "armhf": "armv7hl",
    }.get(arch, arch)


def _mode_permissions(mode: int, executable=False) -> int:
    permissions = mode & 0o777
    if executable:
        permissions |= 0o111
    return permissions


def add_parent_dirs(entries: dict[str, PackageEntry], target: str) -> None:
    parts = [part for part in target.strip("/").split("/")[:-1] if part]
    current = ""
    for part in parts:
        current += "/" + part
        entries.setdefault(current, PackageEntry(current, "dir", 0o755))


def collect_entries(appdir: Path) -> list[PackageEntry]:
    appdir = appdir.resolve()
    if not appdir.is_dir():
        raise ValueError(f"Linux AppDir does not exist: {appdir}")
    if not (appdir / "aw-app").is_file():
        raise ValueError(f"Linux AppDir lacks aw-app: {appdir}")

    entries: dict[str, PackageEntry] = {}

    def put(entry: PackageEntry) -> None:
        add_parent_dirs(entries, entry.target)
        entries[entry.target] = entry

    install_root = "/opt/activitywatch"
    for source in sorted(appdir.rglob("*")):
        relative = source.relative_to(appdir).as_posix()
        target = install_root if relative == "." else f"{install_root}/{relative}"
        try:
            st = source.lstat()
        except OSError as exc:
            raise ValueError(f"cannot inspect AppDir entry {source}: {exc}") from exc
        if stat.S_ISLNK(st.st_mode):
            put(
                PackageEntry(
                    target,
                    "symlink",
                    0o777,
                    linkname=os.readlink(source),
                )
            )
        elif source.is_dir():
            put(PackageEntry(target, "dir", _mode_permissions(st.st_mode) or 0o755))
        elif source.is_file():
            data = source.read_bytes()
            if relative == "activitywatch.desktop":
                data = data.replace(b"Exec=aw-app", b"Exec=/opt/activitywatch/aw-app")
            put(
                PackageEntry(
                    target,
                    "file",
                    _mode_permissions(st.st_mode, os.access(source, os.X_OK)) or 0o644,
                    data=data,
                )
            )
        else:
            raise ValueError(f"unsupported AppDir entry type: {source}")

    # The root directory itself is not yielded by rglob().
    put(PackageEntry(install_root, "dir", 0o755))

    desktop = entries.get(f"{install_root}/activitywatch.desktop")
    icon = entries.get(f"{install_root}/icons/hicolor/128x128/apps/activitywatch.png")
    if desktop is None:
        raise ValueError("Linux AppDir lacks activitywatch.desktop")
    if icon is None:
        raise ValueError("Linux AppDir lacks icons/hicolor/128x128/apps/activitywatch.png")

    for target in (
        "/etc/xdg/autostart/activitywatch.desktop",
        "/usr/share/applications/activitywatch.desktop",
    ):
        put(PackageEntry(target, "file", 0o644, data=desktop.data))
    put(
        PackageEntry(
            "/usr/share/icons/hicolor/128x128/apps/activitywatch.png",
            "file",
            0o644,
            data=icon.data,
        )
    )
    return [entries[target] for target in sorted(entries)]


def tar_bytes(entries: list[PackageEntry], extra_files: dict[str, bytes] | None = None) -> bytes:
    raw = BytesIO()
    with gzip.GzipFile(fileobj=raw, mode="wb", compresslevel=9, mtime=0) as gz:
        with tarfile.open(fileobj=gz, mode="w", format=tarfile.GNU_FORMAT) as archive:
            for entry in entries:
                name = "." + entry.target
                if entry.kind == "dir":
                    name += "/"
                info = tarfile.TarInfo(name)
                info.mtime = 0
                info.uid = 0
                info.gid = 0
                info.uname = "root"
                info.gname = "root"
                info.mode = entry.mode
                if entry.kind == "dir":
                    info.type = tarfile.DIRTYPE
                    archive.addfile(info)
                elif entry.kind == "symlink":
                    info.type = tarfile.SYMTYPE
                    info.linkname = entry.linkname
                    archive.addfile(info)
                else:
                    info.size = len(entry.data)
                    archive.addfile(info, BytesIO(entry.data))
            for name, data in sorted((extra_files or {}).items()):
                info = tarfile.TarInfo("./" + name)
                info.mtime = 0
                info.uid = 0
                info.gid = 0
                info.uname = "root"
                info.gname = "root"
                info.mode = 0o644
                info.size = len(data)
                archive.addfile(info, BytesIO(data))
    return raw.getvalue()


def ar_member(name: str, data: bytes) -> bytes:
    if len(name) > 15 or "/" in name:
        raise ValueError(f"unsupported ar member name: {name!r}")
    header = (
        f"{name:<16}{0:<12}{0:<6}{0:<6}{0o100644:<8o}{len(data):<10}`\n".encode("ascii")
    )
    if len(header) != 60:
        raise AssertionError("invalid ar header length")
    return header + data + (b"\n" if len(data) % 2 else b"")


def deb_control(version: str, arch: str, entries: list[PackageEntry], edition: str) -> bytes:
    installed_size = (sum(entry.installed_size for entry in entries) + 1023) // 1024
    package = "activitywatch" if edition == "standard" else "activitywatch-research"
    text = f"""Package: {package}
Architecture: {deb_arch(arch)}
Maintainer: Erik Bjäreholt <erik@bjareho.lt>
Depends: libc6 (>= 2.35), libgcc-s1, libglib2.0-0, libwayland-client0, libwayland-cursor0, libwayland-egl1, libx11-6, libxtst6, libxcb1, libx11-xcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0, libfontconfig1, libwebkit2gtk-4.1-0, libgtk-3-0, libsoup-3.0-0, libjavascriptcoregtk-4.1-0
Priority: optional
Version: {version}
Installed-Size: {installed_size}
Description: Open source time tracker
 https://github.com/ActivityWatch/activitywatch
"""
    return text.encode("utf-8")


def build_deb(entries: list[PackageEntry], output: Path, version: str, arch: str, edition: str) -> None:
    md5_lines = []
    for entry in entries:
        if entry.kind == "file":
            digest = hashlib.md5(entry.data, usedforsecurity=False).hexdigest()
            md5_lines.append(f"{digest}  {entry.target.lstrip('/')}\n")
    control_files = {
        "control": deb_control(version, arch, entries, edition),
        "md5sums": "".join(md5_lines).encode("ascii"),
    }
    control_tar = tar_bytes([], control_files)
    data_tar = tar_bytes(entries)
    archive = (
        b"!<arch>\n"
        + ar_member("debian-binary", DEBIAN_BINARY)
        + ar_member("control.tar.gz", control_tar)
        + ar_member("data.tar.gz", data_tar)
    )
    output.write_bytes(archive)
    output.chmod(0o644)


def cpio_newc(entries: list[PackageEntry]) -> bytes:
    out = bytearray()
    inode = 1

    def write_record(name: str, mode: int, data: bytes, mtime: int = 0) -> None:
        nonlocal inode
        encoded_name = name.encode("utf-8") + b"\0"
        fields = [
            inode,
            mode,
            0,
            0,
            1,
            mtime,
            len(data),
            0,
            0,
            0,
            0,
            len(encoded_name),
            0,
        ]
        header = "070701" + "".join(f"{value & 0xffffffff:08x}" for value in fields)
        out.extend(header.encode("ascii"))
        out.extend(encoded_name)
        out.extend(b"\0" * ((4 - ((110 + len(encoded_name)) % 4)) % 4))
        out.extend(data)
        out.extend(b"\0" * ((4 - (len(data) % 4)) % 4))
        inode += 1

    for entry in entries:
        name = entry.target.lstrip("/")
        if entry.kind == "dir":
            write_record(name, stat.S_IFDIR | entry.mode, b"")
        elif entry.kind == "symlink":
            write_record(
                name,
                stat.S_IFLNK | 0o777,
                entry.linkname.encode("utf-8"),
            )
        else:
            write_record(name, stat.S_IFREG | entry.mode, entry.data)
    write_record("TRAILER!!!", 0, b"")
    return bytes(out)


def gzip_deterministic(data: bytes) -> bytes:
    return gzip.compress(data, compresslevel=9, mtime=0)


def encode_header_value(tag_type: int, values, store: bytearray) -> tuple[int, int]:
    if tag_type in (RPM_INT16, RPM_INT32, RPM_INT64):
        alignment = {RPM_INT16: 2, RPM_INT32: 4, RPM_INT64: 8}[tag_type]
        store.extend(b"\0" * ((alignment - (len(store) % alignment)) % alignment))
    offset = len(store)
    if tag_type == RPM_STRING:
        encoded = str(values).encode("utf-8") + b"\0"
        store.extend(encoded)
        count = 1
    elif tag_type in (RPM_STRING_ARRAY, RPM_I18NSTRING):
        strings = [str(value) for value in values]
        for value in strings:
            store.extend(value.encode("utf-8") + b"\0")
        count = len(strings)
    elif tag_type == RPM_BIN:
        store.extend(bytes(values))
        count = len(values)
    elif tag_type == RPM_INT16:
        for value in values:
            store.extend(struct.pack(">H", value & 0xFFFF))
        count = len(values)
    elif tag_type == RPM_INT32:
        for value in values:
            store.extend(struct.pack(">I", value & 0xFFFFFFFF))
        count = len(values)
    elif tag_type == RPM_INT64:
        for value in values:
            store.extend(struct.pack(">Q", value & 0xFFFFFFFFFFFFFFFF))
        count = len(values)
    else:
        raise ValueError(f"unsupported RPM header type {tag_type}")
    return offset, count


def rpm_header(items: list[tuple[int, int, object]], region_tag: int | None = None) -> bytes:
    indexed = []
    store = bytearray()
    for tag, tag_type, values in sorted(items, key=lambda item: item[0]):
        offset, count = encode_header_value(tag_type, values, store)
        indexed.append(struct.pack(">IIII", tag, tag_type, offset, count))

    if region_tag is not None:
        # RPM v4 headers carry an immutable-region tag as their first index
        # entry. Its data is a 16-byte trailer at the end of the store whose
        # negative offset is the byte length of the complete index area. rpm
        # treats headers without this self-describing region as legacy v3
        # headers; modern rpmdb versions can read them but refuse to register
        # them because digest verification no longer has an immutable span.
        entry_count = len(indexed) + 1
        region_offset = len(store)
        trailer = struct.pack(
            ">IIiI",
            region_tag,
            RPM_BIN,
            -(entry_count * 16),
            16,
        )
        store.extend(trailer)
        indexed.insert(
            0,
            struct.pack(">IIII", region_tag, RPM_BIN, region_offset, 16),
        )

    return (
        RPM_HEADER_MAGIC
        + struct.pack(">II", len(indexed), len(store))
        + b"".join(indexed)
        + bytes(store)
    )



def rpm_library_requires(arch: str) -> list[str]:
    # The rpm writer cannot use rpmbuild's automatic ELF dependency scan.
    # Record the shared-library capabilities needed by the staged Linux
    # binaries instead. These names match the NEEDED entries of the CI-built
    # x86_64 artifacts; rpm resolves them against the unversioned soname
    # capabilities provided by glibc, libgcc, libX11, libXtst and libxcb.
    is_64_bit = rpm_arch(arch) in {"x86_64", "aarch64", "riscv64"}
    suffix = "()(64bit)" if is_64_bit else ""
    bit_suffix = "(64bit)" if is_64_bit else ""
    return [
        f"libX11.so.6{suffix}",
        f"libXtst.so.6{suffix}",
        f"libxcb.so.1{suffix}",
        f"libX11-xcb.so.1{suffix}",
        f"libXcursor.so.1{suffix}",
        f"libXi.so.6{suffix}",
        f"libxkbcommon.so.0{suffix}",
        f"libxkbcommon-x11.so.0{suffix}",
        f"libwayland-client.so.0{suffix}",
        f"libwayland-cursor.so.0{suffix}",
        f"libwayland-egl.so.1{suffix}",
        f"libgio-2.0.so.0{suffix}",
        f"libfontconfig.so.1{suffix}",
        f"libwebkit2gtk-4.1.so.0{suffix}",
        f"libgtk-3.so.0{suffix}",
        f"libgdk-3.so.0{suffix}",
        f"libsoup-3.0.so.0{suffix}",
        f"libjavascriptcoregtk-4.1.so.0{suffix}",
        f"libgobject-2.0.so.0{suffix}",
        f"libglib-2.0.so.0{suffix}",
        f"libc.so.6{suffix}",
        # Release Linux binaries are built on Ubuntu 22.04/glibc 2.35. The
        # unversioned soname alone would let older distros install a package
        # whose dynamic symbol references cannot resolve.
        f"libc.so.6(GLIBC_2.35){bit_suffix}",
        f"libm.so.6{suffix}",
        f"libgcc_s.so.1{suffix}",
    ]

def rpm_path_metadata(entries: list[PackageEntry]):
    dirnames: list[str] = []
    dirindex_by_name: dict[str, int] = {}
    basenames = []
    dirindexes = []
    for entry in entries:
        dirname = posixpath.dirname(entry.target)
        if dirname != "/":
            dirname += "/"
        basename = posixpath.basename(entry.target)
        if dirname not in dirindex_by_name:
            dirindex_by_name[dirname] = len(dirnames)
            dirnames.append(dirname)
        basenames.append(basename)
        dirindexes.append(dirindex_by_name[dirname])
    return dirnames, basenames, dirindexes


def build_rpm(entries: list[PackageEntry], output: Path, version: str, arch: str, edition: str) -> None:
    payload_uncompressed = cpio_newc(entries)
    payload = gzip_deterministic(payload_uncompressed)
    package = "activitywatch" if edition == "standard" else "activitywatch-research"
    version = rpm_version(version)
    release = "1"
    dirnames, basenames, dirindexes = rpm_path_metadata(entries)
    file_sizes = []
    file_modes = []
    file_digests = []
    file_linktos = []
    for entry in entries:
        file_sizes.append(entry.installed_size)
        if entry.kind == "dir":
            mode = stat.S_IFDIR | entry.mode
        elif entry.kind == "symlink":
            mode = stat.S_IFLNK | 0o777
        else:
            mode = stat.S_IFREG | entry.mode
        file_modes.append(mode)
        file_digests.append(
            hashlib.sha256(entry.data).hexdigest() if entry.kind == "file" else ""
        )
        file_linktos.append(entry.linkname)

    count = len(entries)
    installed_size = sum(entry.installed_size for entry in entries)
    provides = [package]
    rpmlib_requires = [
        "rpmlib(CompressedFileNames)",
        "rpmlib(FileDigests)",
        "rpmlib(PayloadFilesHavePrefix)",
    ]
    library_requires = rpm_library_requires(arch)
    requires = rpmlib_requires + library_requires
    require_versions = ["3.0.4-1", "4.6.0-1", "4.0-1"] + [""] * len(library_requires)
    le = RPMSENSE_LESS | RPMSENSE_EQUAL
    require_flags = [le] * len(rpmlib_requires) + [0] * len(library_requires)
    header_items = [
        (RPMTAG_HEADERI18NTABLE, RPM_STRING_ARRAY, ["C"]),
        (RPMTAG_NAME, RPM_STRING, package),
        (RPMTAG_VERSION, RPM_STRING, version),
        (RPMTAG_RELEASE, RPM_STRING, release),
        (RPMTAG_SUMMARY, RPM_I18NSTRING, ["Open source time tracker"]),
        (
            RPMTAG_DESCRIPTION,
            RPM_I18NSTRING,
            ["Automated time-tracking application suite\nhttps://github.com/ActivityWatch/activitywatch"],
        ),
        (RPMTAG_BUILDTIME, RPM_INT32, [0]),
        (RPMTAG_BUILDHOST, RPM_STRING, "acta-packaging"),
        (RPMTAG_SIZE, RPM_INT32, [installed_size]),
        (RPMTAG_LICENSE, RPM_STRING, "MPL-2.0"),
        (RPMTAG_PACKAGER, RPM_STRING, "ActivityWatch"),
        (RPMTAG_GROUP, RPM_I18NSTRING, ["Applications/Productivity"]),
        (RPMTAG_URL, RPM_STRING, "https://github.com/ActivityWatch/activitywatch"),
        (RPMTAG_OS, RPM_STRING, "linux"),
        (RPMTAG_ARCH, RPM_STRING, rpm_arch(arch)),
        (RPMTAG_FILESIZES, RPM_INT32, file_sizes),
        (RPMTAG_FILEMODES, RPM_INT16, file_modes),
        (RPMTAG_FILERDEVS, RPM_INT16, [0] * count),
        (RPMTAG_FILEMTIMES, RPM_INT32, [0] * count),
        (RPMTAG_FILEDIGESTS, RPM_STRING_ARRAY, file_digests),
        (RPMTAG_FILELINKTOS, RPM_STRING_ARRAY, file_linktos),
        (RPMTAG_FILEFLAGS, RPM_INT32, [0] * count),
        (RPMTAG_FILEUSERNAME, RPM_STRING_ARRAY, ["root"] * count),
        (RPMTAG_FILEGROUPNAME, RPM_STRING_ARRAY, ["root"] * count),
        (RPMTAG_PROVIDEFLAGS, RPM_INT32, [RPMSENSE_EQUAL]),
        (RPMTAG_PROVIDEVERSION, RPM_STRING_ARRAY, [f"{version}-{release}"]),
        (RPMTAG_REQUIRENAME, RPM_STRING_ARRAY, requires),
        (RPMTAG_REQUIREVERSION, RPM_STRING_ARRAY, require_versions),
        (RPMTAG_REQUIREFLAGS, RPM_INT32, require_flags),
        (RPMTAG_RPMVERSION, RPM_STRING, "4.14.0"),
        (RPMTAG_FILEDEVICES, RPM_INT32, [1] * count),
        (RPMTAG_FILEINODES, RPM_INT32, list(range(1, count + 1))),
        (RPMTAG_FILELANGS, RPM_STRING_ARRAY, [""] * count),
        (RPMTAG_DIRINDEXES, RPM_INT32, dirindexes),
        (RPMTAG_BASENAMES, RPM_STRING_ARRAY, basenames),
        (RPMTAG_DIRNAMES, RPM_STRING_ARRAY, dirnames),
        (RPMTAG_PAYLOADFORMAT, RPM_STRING, "cpio"),
        (RPMTAG_PAYLOADCOMPRESSOR, RPM_STRING, "gzip"),
        (RPMTAG_PAYLOADFLAGS, RPM_STRING, "9"),
        (RPMTAG_FILEDIGESTALGO, RPM_INT32, [RPM_HASH_SHA256]),
        (RPMTAG_PAYLOADSHA256, RPM_STRING_ARRAY, [hashlib.sha256(payload).hexdigest()]),
        (
            RPMTAG_PAYLOADSHA256ALT,
            RPM_STRING_ARRAY,
            [hashlib.sha256(payload_uncompressed).hexdigest()],
        ),
    ]
    header_items.append((RPMTAG_PROVIDENAME, RPM_STRING_ARRAY, provides))
    header = rpm_header(header_items, 63)

    signature_items = [
        (RPMSIGTAG_SHA256, RPM_STRING, hashlib.sha256(header).hexdigest()),
        (RPMSIGTAG_SHA1, RPM_STRING, hashlib.sha1(header, usedforsecurity=False).hexdigest()),
        (RPMSIGTAG_SIZE, RPM_INT32, [len(header) + len(payload)]),
        (RPMSIGTAG_MD5, RPM_BIN, hashlib.md5(header + payload, usedforsecurity=False).digest()),
        (RPMSIGTAG_PAYLOADSIZE, RPM_INT32, [len(payload_uncompressed)]),
    ]
    signature = rpm_header(signature_items, 62)
    signature += b"\0" * ((8 - (len(signature) % 8)) % 8)

    name_bytes = package.encode("utf-8")[:65] + b"\0"
    name_bytes = name_bytes.ljust(66, b"\0")
    lead = (
        RPM_MAGIC
        + bytes([3, 0])
        + struct.pack(">H", 0)
        + struct.pack(">H", 1)
        + name_bytes
        + struct.pack(">H", 1)
        + struct.pack(">H", 5)
        + (b"\0" * 16)
    )
    if len(lead) != 96:
        raise AssertionError("invalid RPM lead length")
    output.write_bytes(lead + signature + header + payload)
    output.chmod(0o644)


def package_paths(output_dir: Path, asset_prefix: str, version: str, arch: str):
    base = f"{asset_prefix}-{version}-linux-{arch}"
    return (
        output_dir / f"{base}-deb.deb",
        output_dir / f"{base}-rpm.rpm",
    )


def default_asset_prefix(edition: str) -> str:
    return "activitywatch-rune-research" if edition == "research" else "activitywatch-rune"


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--appdir", required=True, type=Path)
    parser.add_argument("--version", required=True)
    parser.add_argument("--arch", required=True)
    parser.add_argument("--output-dir", required=True, type=Path)
    parser.add_argument("--edition", choices=("standard", "research"), default="standard")
    parser.add_argument("--asset-prefix")
    parser.add_argument(
        "--formats",
        default="deb,rpm",
        help="comma-separated package families to build: deb,rpm",
    )
    args = parser.parse_args(argv)

    try:
        version = normalize_release_version(args.version)
        formats = {part.strip().lower() for part in args.formats.split(",") if part.strip()}
        unknown = formats - {"deb", "rpm"}
        if unknown:
            raise ValueError(f"unknown Linux package format(s): {', '.join(sorted(unknown))}")
        if not formats:
            raise ValueError("at least one Linux package format is required")
        entries = collect_entries(args.appdir)
        args.output_dir.mkdir(parents=True, exist_ok=True)
        prefix = args.asset_prefix or default_asset_prefix(args.edition)
        deb_path, rpm_path = package_paths(args.output_dir, prefix, version, args.arch)
        built = []
        if "deb" in formats:
            build_deb(entries, deb_path, version, args.arch, args.edition)
            built.append(deb_path)
        if "rpm" in formats:
            build_rpm(entries, rpm_path, version, args.arch, args.edition)
            built.append(rpm_path)
        for path in built:
            print(f"{path.name}: {path.stat().st_size} bytes")
    except (OSError, ValueError) as exc:
        print(f"linux package build error: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

# -*- coding: utf-8 -*-
"""nvflash 语料历时考古：逐版本提取字符串集，diff 出每代新增的关键面。

输出四类证据：
1. 安全/签名面（certificate/sign/protecton/PSTR/Hulk/secure）——Turing 起
   vBIOS 签名验证是谁加的、GB20x 又加了什么；
2. flash/EEPROM 支持面（厂商型号/IO 路径）——新卡要新 nvflash 的经典原因
   （未知 flash 器件 + 新 flash 控制器）；
3. 驱动接口面（NVAPI/RM 字符串）；
4. 错误/闸门面（Board ID mismatch/unsupported 等）。
"""

import re
from pathlib import Path

BASE = Path(__file__).parent / "NVflash"

TARGETS = [
    ("5.13", BASE / "nvflash5.13" / "nvFlash.exe"),
    ("5.100", BASE / "nvflash_5.100.0.1" / "nvflash.exe"),
    ("5.218-linux", BASE / "NVFlash_Cert_Bypassed_v5.218.0.1_Linux"),
    ("5.227-x64", BASE / "NVFlash_Certs_Bypassed_v5.227_x64"),
    ("5.236-x64", BASE / "NVFlash_Certs_Bypassed_v5.236_x64"),
    ("5.265-x64", BASE / "NVFlash_Certs_Bypassed_v5.265_x64"),
    ("5.287-x64", BASE / "NVFlash_Certs_Bypassed_v5.287_x64"),
    (
        "5.527-x64",
        BASE
        / "nvflash64_Board Id Mismatch Disable_5.527.0"
        / "nvflash64_patched_5.527.0.exe",
    ),
    (
        "5.541-x64",
        BASE
        / "nvflash64_Board Id Mismatch Disable_5.541.0"
        / "nvflash64_patched_5.541.0.exe",
    ),
    (
        "5.590-x64",
        BASE
        / "nvflash64_Board Id Mismatch Disable_5.590.0"
        / "nvflash64_patched_5.590.0.exe",
    ),
    ("5.667", BASE / "NVFlash v5.667 patched" / "nvflash_BoardIDMistMatch_patched.exe"),
    (
        "5.670",
        BASE / "nvflash v5.670.0 patched update3" / "nvflash-5.670.0-Patched.exe",
    ),
    ("5.780", BASE / "OMGVflash_5.780_mismatch_disabled.exe"),
    ("5.814", BASE / "nvflashk_5.814_bypass_mismatch.exe"),
]


def resolve(target):
    if target.is_file():
        return target
    if target.is_dir():
        for pat in ("nvflash*", "nvFlash*", "*.exe", "nvflash"):
            hits = sorted(target.glob(pat))
            for hit in hits:
                if hit.is_file() and not hit.name.endswith((".txt", ".pdf", ".doc")):
                    return hit
    return None


def version_resource(path):
    """FileVersion from the PE VS_VERSIONINFO (via PowerShell-free parse: use strings)."""
    data = path.read_bytes()
    m = re.search(
        rb"F\x00i\x00l\x00e\x00V\x00e\x00r\x00s\x00i\x00o\x00n\x00(?:\x00{2,})([0-9]\x00[0-9\x00.]{7,40})",
        data,
    )
    if m:
        return m.group(1).decode("utf-16-le", "ignore").rstrip("\x00 ")
    return "?"


def ascii_strings(data, min_len=6):
    return set(re.findall(rb"[\x20-\x7e]{%d,}" % min_len, data))


def utf16_strings(data, min_len=6):
    return set(re.findall(rb"(?:[\x20-\x7e]\x00){%d,}" % min_len, data))


def utf16_decode(blob):
    try:
        return blob.decode("utf-16-le")
    except UnicodeDecodeError:
        return ""


KEYWORDS = {
    "security": re.compile(
        r"certificate|sign|protecton|PSTR|Hulk|secure|pubkey|public key|PK\b|RSA|PKCS|"
        r"digest|signature|fuse|SBK|PKC|RSA3072",
        re.I,
    ),
    "flash": re.compile(
        r"eeprom|EEPROM|SPI|spi|flash|Flash|winbond|Winbond|W25|MX25|MXIC|GD25|"
        r"GD25Q|SST25|AT25|M25P|N25Q|MT25|IS25|XM25|GigaDevice|Macronix| Micron|"
        r"flash device|unknown flash|flashaddr",
        re.I,
    ),
    "interface": re.compile(
        r"nvapi|NvAPI|rmapi|RmApi|nvoc|ioctl|DeviceIoControl|nvidiactl|"
        r"\\\\\.\\nv|libnvidia|NVAPI",
        re.I,
    ),
    "gate": re.compile(
        r"mismatch|Mismatch|not supported|unsupported|unsupported EEPROM|"
        r"no supported|unknown| refused|invalid VBIOS|image is not valid|"
        r"PCI ID|board id|Board Id|board ID|protection|write protect",
        re.I,
    ),
    "chipname": re.compile(
        r"\bG(7[0-9]|[8-9][0-9]|10[0-9]|11[0-9]|12[0-9])\b|GP10[0-9]|GM10[0-9]|"
        r"GK10[0-9]|GF10[0-9]|TU10[0-9]|TU11[0-9]|GA10[0-9]|AD10[0-9]|GB10[0-9]|"
        r"GH10[0-9]|GB20[0-9]|A100|H100|Turing|Ampere|Ada|Pascal|Blackwell|Hopper",
        re.I,
    ),
}


def classify(strings_decoded):
    out = {}
    for group, rx in KEYWORDS.items():
        hits = {s for s in strings_decoded if rx.search(s)}
        out[group] = sorted(hits)
    return out


def main():
    corpora = {}
    for label, target in TARGETS:
        path = resolve(target)
        if path is None:
            print(f"[skip] {label}: binary not found")
            continue
        data = path.read_bytes()
        a = ascii_strings(data)
        u = utf16_decode(b"".join(sorted(utf16_strings(data))))
        decoded = {s.decode("ascii", "ignore") for s in a} | {u}
        corpora[label] = decoded
        print(
            f"[ok] {label}: {path.name}, {len(data) // (1024 * 1024)} MB, "
            f"FileVersion={version_resource(path)}, strings={len(decoded)}"
        )

    print("\n=== 相邻版本代际新增（关键字面）===")
    labels = list(corpora)
    for prev, cur in zip(labels, labels[1:]):
        added = corpora[cur] - corpora[prev]
        print(f"\n--- {prev} → {cur}: +{len(added)} strings ---")
        for group, rx in KEYWORDS.items():
            hits = sorted(s for s in added if rx.search(s))
            if hits:
                print(f"  [{group}] +{len(hits)}:")
                for s in hits[:14]:
                    print(f"    {s[:150]}")

    print("\n=== 安全面随版本演进（每版计数）===")
    for label in labels:
        cls = classify(corpora[label])
        print(f"  {label:>12}: " + " ".join(f"{g}={len(v)}" for g, v in cls.items()))


if __name__ == "__main__":
    main()

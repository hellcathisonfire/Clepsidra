"""Collect every translatable English string (Slint @tr + Rust t/tf) into a list."""
import re, glob, json, sys
keys = []
def add(k):
    if k and k not in keys: keys.append(k)
for p in sorted(glob.glob('ui/*.slint')):
    for m in re.finditer(r'@tr\("((?:[^"\\]|\\.)*)"', open(p).read()):
        add(m.group(1))
for p in sorted(glob.glob('src/**/*.rs', recursive=True)):
    if p.endswith('demo.rs') or p.endswith('i18n_table.rs'): continue
    s = open(p).read()
    for m in re.finditer(r'\btf?\(\s*"((?:[^"\\]|\\.)*)"', s):
        add(m.group(1))
    # t(if cond { "A" } else { "B" }) and similar
    for m in re.finditer(r'\bt\(if [^{]*\{\s*"([^"]+)"\s*\}(?:\s*else if [^{]*\{\s*"([^"]+)"\s*\})?\s*else\s*\{\s*"([^"]+)"', s, re.S):
        for g in m.groups(): add(g)
extra = ["All","Downloading","Torbox","Seeding","Completed","Paused","Errored",
 "Add torrent","Add · download from Torbox","Add · send to Torbox","Not connected","Key saved",
 "Normal download","Normal upload","Alt download","Alt upload","Keep seeding until","Auto-start after","Parallel streams","Listening port",
 "Torbox · HTTP × 16 streams","Waiting on Torbox · caching","Extracting · 1 of 2","Error · file moved or missing",
 "Downloaded","Uploaded","Ratio","Title","Year","Season","Episode","Quality","Audio","Subtitles","Codec","HDR","Down speed","Up speed","Connections","Seeds","Peers seen","Total size","Save path","Pieces","Added","Info hash","Limit","Source","Peer-to-peer"]
for e in extra: add(e)
json.dump(keys, sys.stdout, ensure_ascii=False, indent=0)

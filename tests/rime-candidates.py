"""Print candidates from librime using an isolated copy of Haven's Rime data."""

import argparse
import ctypes as c
import os
from pathlib import Path


def common_characters(path):
    result = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        character, spelling, _ = line.split("\t")
        result.setdefault(spelling, []).append(character)
    return result


class Traits(c.Structure):
    _fields_ = [
        ("data_size", c.c_int),
        ("shared_data_dir", c.c_char_p),
        ("user_data_dir", c.c_char_p),
        ("distribution_name", c.c_char_p),
        ("distribution_code_name", c.c_char_p),
        ("distribution_version", c.c_char_p),
        ("app_name", c.c_char_p),
        ("modules", c.c_void_p),
        ("min_log_level", c.c_int),
        ("log_dir", c.c_char_p),
    ]


class Candidate(c.Structure):
    _fields_ = [("text", c.c_char_p), ("comment", c.c_char_p), ("reserved", c.c_void_p)]


class Iterator(c.Structure):
    _fields_ = [("ptr", c.c_void_p), ("index", c.c_int), ("candidate", Candidate)]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("user_data", help="Disposable Rime user-data directory")
    parser.add_argument("inputs", nargs="+")
    parser.add_argument("--shared-data", default="/usr/share/rime-data")
    parser.add_argument("--expect", action="append", default=[], metavar="PINYIN=字,字")
    parser.add_argument("--pages", type=int, choices=range(1, 11), default=1)
    parser.add_argument("--expect-second", action="append", default=[], metavar="PINYIN=字,字")
    parser.add_argument("--check-common", action="store_true",
                        help="Check coverage across the first two pages of the full table")
    args = parser.parse_args()
    expected = dict(item.split("=", 1) for item in args.expect)
    expected_second = dict(item.split("=", 1) for item in args.expect_second)
    common = {}
    if args.check_common:
        common = common_characters(Path(args.user_data) / "haven_common.txt")
        if len(common) < 400:
            parser.error(f"Common-character table covers only {len(common)} spellings")
    spellings = dict.fromkeys([*args.inputs, *sorted(common)])
    coverage = []
    later_coverage = []
    engine = c.CDLL("librime.so.1")

    def bind(name, result, *params):
        function = getattr(engine, "Rime" + name)
        function.restype = result
        function.argtypes = params
        return function

    session_type = c.c_size_t
    traits = Traits(
        c.sizeof(Traits) - c.sizeof(c.c_int),
        os.fsencode(args.shared_data),
        os.fsencode(args.user_data),
        b"Haven probe", b"haven-probe", b"1", b"rime.haven-probe",
        None, 2, b"",
    )
    bind("Setup", None, c.POINTER(Traits))(c.byref(traits))
    bind("Initialize", None, c.POINTER(Traits))(c.byref(traits))
    session = bind("CreateSession", session_type)()
    select_schema = bind("SelectSchema", c.c_int, session_type, c.c_char_p)
    clear = bind("ClearComposition", None, session_type)
    key = bind("ProcessKey", c.c_int, session_type, c.c_int, c.c_int)
    begin = bind("CandidateListBegin", c.c_int, session_type, c.POINTER(Iterator))
    next_candidate = bind("CandidateListNext", c.c_int, c.POINTER(Iterator))
    end = bind("CandidateListEnd", None, c.POINTER(Iterator))

    failed = False
    try:
        if not session or not select_schema(session, b"wanxiang_pure"):
            raise SystemExit("Could not load wanxiang_pure")
        for spelling in spellings:
            clear(session)
            for char in spelling:
                key(session, ord(char), 0)
            it = Iterator()
            candidates = []
            pages_to_read = args.pages
            if spelling in common or spelling in expected_second:
                pages_to_read = max(pages_to_read, 2)
            if begin(session, c.byref(it)):
                try:
                    while len(candidates) < pages_to_read * 6 and next_candidate(c.byref(it)):
                        candidates.append(it.candidate.text.decode("utf-8"))
                finally:
                    end(c.byref(it))
            if spelling in args.inputs:
                pages = [" ".join(candidates[i:i + 6]) for i in range(0, len(candidates), 6)]
                print(f"{spelling}: {' | '.join(pages)}")
            if spelling in common:
                strongest = common[spelling][:4]
                matches = len(set(strongest).intersection(candidates[:6]))
                coverage.append((spelling, matches, len(strongest)))
                next_group = common[spelling][6:12]
                if next_group:
                    matches = len(set(next_group).intersection(candidates[:12]))
                    later_coverage.append((spelling, matches, len(next_group)))
            for want, page in ((expected, candidates[:6]), (expected_second, candidates[6:12])):
                if spelling not in want:
                    continue
                wanted = want[spelling].split(",")
                missing = set(wanted) - set(page)
                if missing:
                    page_number = 1 if want is expected else 2
                    print(f"  Missing from page {page_number}: {' '.join(sorted(missing))}")
                    failed = True
                elif want is expected_second and [word for word in page if word in wanted] != wanted:
                    print(f"  Unexpected order on page 2. Expected: {' '.join(wanted)}")
                    failed = True
    finally:
        if session:
            bind("DestroySession", c.c_int, session_type)(session)
        bind("Finalize", None)()
    if common and len(later_coverage) < 100:
        print(f"Only {len(later_coverage)} spellings have enough common characters for page two")
        failed = True
    for name, rows in (("First-page", coverage), ("Second-group", later_coverage)):
        if not rows:
            continue
        matches = sum(found for _, found, _ in rows)
        total = sum(size for _, _, size in rows)
        print(f"{name} common-character coverage: {matches}/{total} "
              f"({matches / total:.1%}) across {len(rows)} spellings")
        if matches * 100 < total * 90:
            print("Coverage must be at least 90%. Lowest scoring spellings:")
            for spelling, found, size in sorted(rows, key=lambda row: row[1] / row[2])[:12]:
                print(f"  {spelling}: {found}/{size}")
            failed = True
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())

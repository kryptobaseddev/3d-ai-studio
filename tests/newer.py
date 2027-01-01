"""What only Rust does since 2027-01-01: the second slicer, where a print's time goes, how much to flush between colors, and the files on
a printer. The Python version stays as it was until it goes, so tests that compare the two leave these out."""
NEW = {"slicer", "slicers", "orcaslicer", "time_parts", "flush_multiplier", "printer_files"}


def older(x):
    """An answer without the parts Python never had."""
    if isinstance(x, dict):
        return {k: older(v) for k, v in x.items() if k not in NEW and not (k == "description" and x.get("name") == "print_prepare")}
    if isinstance(x, (list, tuple)):
        return type(x)(older(v) for v in x if not (isinstance(v, dict) and (v.get("key") in NEW or v.get("name") in NEW)))
    return x.replace("goal, id, slicer", "goal, id").replace("slicer, ", "").replace(", slicer", "") if isinstance(x, str) and " it takes " in x else x

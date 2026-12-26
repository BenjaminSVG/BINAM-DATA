import sys
import traceback
from pathlib import Path

import pandas as pd


def encode_text(value):
    return "s" + value.encode("utf-8").hex()


def encode(value):
    if pd.api.types.is_scalar(value) and pd.isna(value):
        return "s"
    return encode_text(str(value))


def main():
    script_file = "user-script.txt"
    scope = {"__name__": "__main__", "__file__": script_file}
    load_inputs(scope, query=True)
    workspace = Path.cwd()
    source = (workspace / script_file).read_text(encoding="utf-8")
    try:
        # Desktop's diagnostics number the first line of user source as line 13.
        exec(compile("\n" * 12 + source, script_file, "exec"), scope)
    except Exception as error:
        sys.stderr.writelines(traceback.format_exception_only(type(error), error))
        return False

    remaining_items = 1_000_000
    remaining_bytes = 50 * 1024 * 1024
    with (workspace / "output.tsv").open("wb") as output:
        def write(text):
            nonlocal remaining_bytes
            data = text.encode("ascii")
            remaining_bytes -= len(data)
            if remaining_bytes < 0:
                raise ValueError("Binam Data output exceeded 50 MiB")
            output.write(data)

        def row(cells):
            write("v")
            for cell in cells:
                write("\t")
                write(cell)
            write("\n")

        write(SIGNATURE)
        for name, value in scope.items():
            if not isinstance(value, pd.DataFrame):
                continue
            height, width = value.shape
            remaining_items -= (1 + height) * (1 + width)
            if remaining_items < 0:
                raise ValueError("Binam Data output exceeded one million cells and structural items")
            row((encode_text(name), str(height)))
            row(encode_text(str(col)) for col in value.columns)
            if width == 0:
                for _ in range(height):
                    row(())
            elif height:
                # pandas formats temporal columns as a whole (e.g. date-only at midnight).
                columns = (
                    col.astype(str).where(col.notna()) if col.dtype.kind in "mM" else col
                    for _, col in value.items()
                )
                for values in zip(*columns):
                    row(encode(cell) for cell in values)
    return True


sys.stderr.reconfigure(encoding="utf-8", errors="backslashreplace")
sys.exit(0 if main() else 1)

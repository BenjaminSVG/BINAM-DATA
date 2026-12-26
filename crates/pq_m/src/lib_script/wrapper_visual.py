import math
import sys
from pathlib import Path

import matplotlib.pyplot as plt


def main():
    width, height, dpi = map(int, sys.argv[1:])
    workspace = Path.cwd()
    output = workspace / "visual.png"
    scope = {"__name__": "__main__", "__file__": "user-script.txt"}
    load_inputs(scope)
    dataset = scope["dataset"]
    scope["dataset"] = (dataset.drop_duplicates(ignore_index=True)
                        if len(dataset.columns) else dataset.iloc[:1])
    plt.ioff()

    def show(*args, **kwargs):
        if not plt.get_fignums():
            return
        figure = plt.gcf()
        # Prevent floating-point roundoff from rounding the canvas down a pixel.
        figure.set_size_inches(math.nextafter(width / dpi, math.inf),
                               math.nextafter(height / dpi, math.inf))
        with plt.rc_context({"savefig.bbox": None}):
            figure.savefig(output, format="png", dpi=dpi)

    plt.show = show
    source = (workspace / "user-script.txt").read_text(encoding="utf-8")
    exec(compile(source, "user-script.txt", "exec"), scope)


main()

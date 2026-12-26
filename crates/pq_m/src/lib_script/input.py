SIGNATURE = "Binam-script-1\n"


def fields(line):
    return line.rstrip("\n").split("\t")[1:]


def decode(field):
    kind, value = field[0], field[1:]
    if kind == "s":
        return bytes.fromhex(value).decode("utf-8")
    if kind == "b":
        return value == "1"
    if kind == "n":
        return float(value)
    if kind == "i":
        return int(value)
    if kind == "z":
        return None
    raise ValueError("Invalid Binam Data input field")


def load_inputs(scope, query=False):
    import pandas as pd

    with open("input.tsv", encoding="ascii") as input_file:
        if input_file.readline() != SIGNATURE:
            raise ValueError("Invalid Binam Data input")
        for line in input_file:
            name, count = fields(line)
            columns = [decode(col) for col in fields(next(input_file))]
            rows = [[decode(field) for field in fields(next(input_file))]
                    for _ in range(int(count))]
            frame = pd.DataFrame(rows, columns=columns)
            if query:
                for index, (_, values) in enumerate(frame.items()):
                    if values.dtype == object and pd.api.types.infer_dtype(values) == "boolean":
                        frame.isetitem(index, values.where(values.notna(), float("nan")))
            scope[decode(name)] = frame

"""The text report (see README.md)."""


def table(totals):
    names = list(totals)
    width = max(len(name) for name in names)
    amounts = {name: f"{value:.2f}" for name, value in totals.items()}
    amount_width = max(len(a) for a in amounts.values())
    lines = []
    for name in names:
        if name == "TOTAL":
            lines.append("-" * (width + 2 + amount_width))
        lines.append(f"{name.ljust(width)}  {amounts[name].rjust(amount_width)}")
    return "\n".join(lines) + "\n"

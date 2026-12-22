"""Print the first difference between the left and right pages of a
golden-replay panic in a check.sh output file. Scratch: not part of the
repo; delete after use."""

import ast
import re
import sys

text = open(sys.argv[1]).read()
match = re.search(r'left:\s*(".*"),\s*right:\s*(".*"),\n\s*((?:new|edit|profile)-)\S+', text, re.S)
if not match:
    match = re.search(r'left:\s*(".*"),\s*right:\s*(".*")', text, re.S)
left, right = ast.literal_eval(match.group(1)), ast.literal_eval(match.group(2))
print("case:", match.group(3) if match.lastindex == 3 else "?")
print("lengths:", len(left), len(right))
n = next((k for k in range(min(len(left), len(right))) if left[k] != right[k]), min(len(left), len(right)))
print("at:", n)
print("left :", repr(left[max(0, n - 140):n + 180]))
print("right:", repr(right[max(0, n - 140):n + 180]))

"""Verifier for the bounded Python projection language. No eval, exec or model imports."""
import ast
from dataclasses import dataclass
import re

from ledger import Refused, need, sha

KEYS = ("assistanceCaseId", "nodeVisitId", "custodyResponsiblePrincipalId",
        "decisionRevision", "classification", "custodyState")


@dataclass(frozen=True)
class Program:
    source: str
    paths: tuple

    def apply(self, row):
        need(type(row) is dict, "non-object")
        result = {}
        for name, path in self.paths:
            value = row
            for key in path:
                need(type(value) is dict and key in value, "missing binding")
                value = value[key]
            need(value is None or type(value) in (str, int), "non-scalar result")
            result[name] = value
        return result


def literal(node):
    need(isinstance(node, ast.Constant) and type(node.value) is str
         and re.fullmatch(r"[a-zA-Z][a-zA-Z0-9_]{0,39}", node.value), "field name")
    return node.value


def verify(raw):
    """Convert a single return of literal paths into a pure, nested lookup."""
    need(type(raw) is bytes and 0 < len(raw) <= 2048 and raw.isascii(), "source length")
    try:
        tree = ast.parse(raw.decode("ascii"))
    except (SyntaxError, RecursionError, ValueError) as exc:
        raise Refused("syntax") from exc
    need(sum(1 for _ in ast.walk(tree)) <= 120 and len(tree.body) == 1
         and isinstance(tree.body[0], ast.FunctionDef), "function count")
    fn = tree.body[0]
    need(fn.name == "decode" and not fn.decorator_list and fn.returns is None
         and not getattr(fn, "type_params", []) and not fn.args.posonlyargs
         and not fn.args.kwonlyargs and not fn.args.vararg and not fn.args.kwarg
         and not fn.args.defaults and len(fn.args.args) == 1
         and fn.args.args[0].arg == "row" and not fn.args.args[0].annotation,
         "function signature")
    need(len(fn.body) == 1 and isinstance(fn.body[0], ast.Return)
         and isinstance(fn.body[0].value, ast.Dict), "return one dictionary")
    fields = fn.body[0].value
    names = tuple(map(literal, fields.keys))
    need(sorted(names) == sorted(KEYS), "output keys")
    paths = []
    for name, expr in zip(names, fields.values, strict=True):
        path = []
        while isinstance(expr, ast.Subscript):
            path.append(literal(expr.slice))
            expr = expr.value
        need(isinstance(expr, ast.Name) and expr.id == "row" and 1 <= len(path) <= 3,
             "only field lookups")
        paths.append((name, tuple(reversed(path))))
    return Program(sha(raw), tuple(sorted(paths)))

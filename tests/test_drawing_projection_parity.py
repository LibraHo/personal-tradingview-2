"""Compare strict API objects and legacy browser workspaces with the V1 implementation."""

import copy
import importlib
import json
import unittest

from app import drawing_api
from test_order_preview_parity import legacy


def frozen():
    return importlib.import_module(legacy().__package__ + ".drawing_api")


def capture(fn, *args):
    try:
        return json.dumps(fn(*args), ensure_ascii=False)
    except Exception as error:
        return type(error).__name__, str(error)


class DrawingProjectionParity(unittest.TestCase):
    def test_styles_points_and_ratios(self):
        old = frozen()
        points = [{"time": 1, "price": 2**54}, {"time": 3, "price": 2**54 + 1}]
        for kind in ["horizontal", "trend", "measure", "fib"]:
            base = {"price": 2**55 + 1} if kind == "horizontal" else {"points": points}
            if kind == "measure":
                base = {
                    "axis": "vertical",
                    "points": [points[0], dict(points[1], time=1)],
                }
            patches = [
                {},
                {"timeframeScope": "all"},
                {"timeframeScope": None},
                {"color": "#aF0001"},
                {"color": "#abc"},
                {"color": []},
                {"lineWidth": 3.0},
                {"lineWidth": True},
                {"lineStyle": 0},
                {"lineStyle": 2**120},
                {"visible": 0},
                {"visible": False},
                {"unexpected": True},
                {"points": [None, {}]},
                {"price": float("inf")},
                {"price": 2**1200},
                {"points": [points[0], dict(points[0])]},
                {"points": [points[0], dict(points[1], time=4102444801)]},
                {
                    "axis": "horizontal",
                    "points": [points[0], dict(points[1], price=points[0]["price"])],
                },
                {"extend": []},
                {"extend": "both"},
                {"levels": [1.0, 1, 0.0, -0.0, 4.236]},
                {"levels": list(range(33))},
                {"levelColors": [1]},
                {
                    "levelColors": {
                        "１": "#00ff00",
                        "1.0": "#ffffff",
                        "1e-06": "#ABC123",
                        "bad": False,
                    }
                },
                {"levelColors": {"+4.236": "#abcdef", "-0": "#FF0000"}},
                {"levelColors": {"4.237": "#ffffff"}},
            ]
            for strict in (False, True):
                for patch in patches:
                    args = (dict(base, **patch), kind, "测试", strict)
                    with self.subTest(kind=kind, strict=strict, patch=patch):
                        self.assertEqual(
                            capture(old.clean_object, *args),
                            capture(drawing_api.clean_object, *args),
                        )

    def test_legacy_projection_ids_caps_and_conflict_merge(self):
        old = frozen()
        key = "US.TEST:5m"
        styles = [
            1,
            "3",
            True,
            None,
            {"price": 0},
            {"id": "a", "price": 3},
            {"id": "a", "price": 4},
            {"id": "a\n", "price": 5},
            {"id": "é", "price": 4},
            {"id": "horizontal-US.TEST:5m-10", "price": 6},
            {"price": 7},
        ] + list(range(120))
        points = [{"time": 1, "price": 10}, {"time": 2, "price": 12}]
        source = dict(
            drawings={key: styles, "ignored": False},
            trends={key: [points, {}]},
            measures={
                key: [
                    {
                        "points": [points[0], dict(points[0], price=9)],
                        "axis": "vertical",
                    }
                ]
            },
            fibos={key: [{"points": points, "levels": [1, 1.0, 4.236]}]},
            symbols=["test"],
            drawingsHidden={"US.X:5m": False, key: [2]},
            extra={"label": "用户偏好"},
        )
        for workspace in [
            source,
            {"markets": {"US": source, "CN": dict(source), "HK": {"custom": [1]}}},
            None,
            [],
            {"markets": None},
            {"markets": {"CN": [], "US": {"fibos": "bad", "drawingsHidden": "bad"}}},
        ]:
            original = copy.deepcopy(workspace)
            with self.subTest(market=str(workspace)[:20]):
                self.assertEqual(
                    capture(old.drawing_view, workspace),
                    capture(drawing_api.drawing_view, workspace),
                )
                self.assertEqual(
                    capture(old.merge_drawings, workspace, source),
                    capture(drawing_api.merge_drawings, workspace, source),
                )
                self.assertEqual(workspace, original)

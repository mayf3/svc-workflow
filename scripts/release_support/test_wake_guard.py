import json
import subprocess
import unittest
from unittest.mock import Mock

import wake_guard as guard


class Containment(unittest.TestCase):
    def test_nonempty_complete_or_frozen_is_permitted(self):
        for counts in ([1, 1, 0, 1], [2, 1, 1, 2], [0, 0, 0, 0]):
            rows = counts + [counts[0], 1, "on", "f" * 64]
            self.assertEqual(guard.inventory(lambda _: json.dumps(rows)), (counts, "f" * 64))

    def test_missing_checks_and_unpaired_rows_denied(self):
        for idx, bad in ((0, 0), (1, -1), (2, True), (3, 2), (4, 0), (5, 0),
                         (6, "off"), (7, "bad")):
            row = [1, 1, 0, 1, 1, 1, "on", "f" * 64]
            row[idx] = bad
            with self.subTest(idx=idx), self.assertRaises(ValueError):
                guard.inventory(lambda _: json.dumps(row))

    def test_row_replacement_not_hidden_by_equal_counts(self):
        self.assertNotEqual(guard.seal("snapshot", ([1, 1, 0, 1], "f" * 64)),
                            guard.seal("snapshot", ([1, 1, 0, 1], "e" * 64)))

    def test_stop_and_lost_acknowledgement_both_allow_exactly_one_forward_action(self):
        for err in (None, OSError(), subprocess.TimeoutExpired("stop", 1),
                    subprocess.CalledProcessError(1, "stop")):
            request = Mock(side_effect=err)
            free = Mock(side_effect=[False, True, OSError(), True, True])
            self.assertEqual(guard.stop_confirmed(request, free, pause=lambda _: None),
                             "confirmed_after_error")
            request.assert_called_once_with()
            self.assertEqual(free.call_count, 5)
        self.assertEqual(guard.stop_confirmed(lambda: None, lambda: True, pause=lambda _: None), "confirmed")

    def test_uncertain_stop_is_not_retried(self):
        for state in (False, None, 1, OSError()):
            request = Mock(side_effect=subprocess.TimeoutExpired("stop", 1))
            with self.assertRaises(TimeoutError):
                guard.stop_confirmed(request, Mock(side_effect=[True, state]), timeout=1,
                                     monotonic=iter([0, 0, 1]).__next__, pause=lambda _: None)
            request.assert_called_once_with()

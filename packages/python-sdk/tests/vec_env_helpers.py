"""Shared verification helpers for PyVecEnv and v1/v2 feature binding tests."""

from __future__ import annotations

import threading
import time
import unittest
import warnings
from collections.abc import Callable, Iterable

import numpy as np
import torch


def assert_writable_contiguous_arrays(
    test_case: unittest.TestCase,
    items: Iterable[tuple[str, object]],
    *,
    allowed_dtypes: tuple[np.dtype, ...] = (
        np.dtype(np.float32),
        np.dtype(np.int32),
        np.dtype(np.bool_),
    ),
) -> None:
    """Verify every NumPy array in `items` is writable, C-contiguous, and torch-compatible."""
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        for key, value in items:
            if not isinstance(value, np.ndarray):
                continue
            test_case.assertTrue(value.flags.writeable, f"{key} must be writable")
            test_case.assertTrue(value.flags.c_contiguous, f"{key} must be C-contiguous")
            test_case.assertIn(
                value.dtype,
                allowed_dtypes,
                f"unexpected dtype for {key}: {value.dtype}",
            )
            tensor = torch.from_numpy(value)
            test_case.assertEqual(tuple(tensor.shape), value.shape, key)
    non_writable = [w for w in caught if "not writable" in str(w.message).lower()]
    test_case.assertEqual(
        non_writable,
        [],
        f"unexpected non-writable torch warnings: {non_writable}",
    )


def assert_gil_released_during(
    test_case: unittest.TestCase,
    label: str,
    fn: Callable[[], object],
) -> None:
    """Verify a native call releases the GIL so a Python thread makes concurrent progress."""
    stop = threading.Event()
    started = threading.Event()
    lock = threading.Lock()
    active = False
    t0 = 0.0
    t1 = 0.0
    inside_count = 0
    last_inside: float | None = None
    max_gap = 0.0

    def sampler() -> None:
        nonlocal inside_count, last_inside, max_gap
        started.set()
        while not stop.is_set():
            with lock:
                if active:
                    now = time.perf_counter()
                    if now > t0:
                        prev = t0 if last_inside is None else last_inside
                        gap = now - prev
                        if gap > max_gap:
                            max_gap = gap
                        last_inside = now
                        inside_count += 1
            time.sleep(0.0001)

    worker = threading.Thread(target=sampler)
    worker.start()
    test_case.assertTrue(started.wait(timeout=5.0))
    with lock:
        t0 = time.perf_counter()
        active = True
    try:
        fn()
    finally:
        with lock:
            t1 = time.perf_counter()
            active = False
        stop.set()
        worker.join(timeout=5.0)

    elapsed = t1 - t0
    test_case.assertGreaterEqual(
        inside_count,
        2,
        f"{label}: worker recorded only {inside_count} timestamps inside {elapsed*1000:.2f}ms call",
    )
    assert last_inside is not None
    max_gap = max(max_gap, t1 - last_inside)
    # If Rust held the GIL for the native call, the worker would freeze for the
    # entire native duration (max_gap >= ~0.95 * elapsed).
    test_case.assertLess(
        max_gap,
        0.75 * elapsed,
        f"{label}: worker stalled for {max_gap*1000:.2f}ms out of {elapsed*1000:.2f}ms (GIL not released)",
    )

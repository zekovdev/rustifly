"""Reproduce the 44.1 kHz transition window. No fitting occurs during playback."""

import numpy as np
from scipy.optimize import linprog


def design():
    sample_rate = 44100
    cutoff = 42050 / sample_rate
    u = np.arange(-64, 64, 0.125)
    k = np.arange(7)
    basis = cutoff / 8 * np.sinc(u * cutoff)[:, None] * np.cos(np.outer(u / 64 * np.pi, k))
    freq = np.r_[np.arange(0, 20001, 20), np.arange(22050, 50000, 20), np.arange(50000, 88200, 100)]
    response = np.cos(np.outer(freq * 2 * np.pi / sample_rate, u)) @ basis
    target = (freq < 22050).astype(float)
    weight = np.where((freq < 18000) | (freq > 24000),
                      np.where((freq < 10000) | (freq > 32000), 120, 5), 1)
    error = (response - target[:, None]) * weight[:, None]
    # Minimize maximum weighted error. Centre = one, endpoints = zero.
    result = linprog(
        np.r_[np.zeros(len(k)), 1],
        np.c_[np.r_[error, -error], -np.ones(2 * len(error))],
        np.zeros(2 * len(error)),
        np.c_[np.vstack([np.ones(len(k)), (-1.0)**k]), [0., 0.]],
        [1, 0], bounds=(None, None),
        options=dict(primal_feasibility_tolerance=1e-10, dual_feasibility_tolerance=1e-10),
    )
    if not result.success:
        raise RuntimeError(result.message)
    return result.x[:-1]


if __name__ == "__main__":
    print(design().tolist())

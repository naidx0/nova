import sys
from pathlib import Path

import pytest

TOOL = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOL))

from common import below_normal_priority, load_registry, ref_dir  # noqa: E402

below_normal_priority()


@pytest.fixture(scope="session")
def registry():
    return load_registry()


@pytest.fixture(scope="session")
def refs():
    root = ref_dir()
    if not root.is_dir():
        pytest.skip(f"reference folder not found: {root} (set FIDELITY_REF_DIR)")
    return root

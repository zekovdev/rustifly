"""Copy the production signal path for standalone rustc probes."""
import shutil


def copy_dsp(root, dest):
    for part in ('eq.rs', 'resample.rs', 'limiter.rs'):
        shutil.copyfile(root / 'src' / part, dest / part)
    engine = root / 'src/eq/engine.rs'
    if engine.is_file():
        # No Cargo dependencies in the probe. Strip only serialization annotations.
        code = engine.read_text(encoding='utf8')
        code = code.replace('use serde::{Deserialize, Serialize};', '')
        code = code.replace(', Serialize, Deserialize', '').replace('#[serde(default)]', '')
        (dest / 'eq').mkdir(exist_ok=True)
        (dest / 'eq/engine.rs').write_text(code, encoding='utf8')

"""Receipts for cook memo entries: what one computation read, taken in a fresh worker process.

A worker forks from a forkserver that imported the third-party libraries (PRELOAD) and then this
module's audit hook (cook_receipt_boot), so a worker's hook runs from its first instruction and
sees every checkout file the task's imports and the task read. The parent's main module is not
imported again in the workers. Each worker runs one task and exits.

Under the build's step tracer (HK_STEP_TRACE, host/step_trace/sitecustomize.py) workers are
spawned instead: the tracer follows spawned Python children but cannot account for a fork, and a
step with an unaccounted fork is never skipped again. A spawned worker starts recording when its
task starts; before that it has imported only the standard library and this module.

A receipt holds every checkout module the process imported and every checkout file it opened,
with the content it had when first opened (before any write), every checkout file it wrote, and
the reason it is not to be stored, if any: a program it started that this module cannot account
for, or an error inside the hook. The hook only sees open, rename/replace and process starts:
a listing (os.listdir, os.scandir) or a stat (os.path.exists) of a checkout path is not in the
receipt, so a computation whose result depends on which files exist, rather than on what they
hold, must not be memoised this way.

Not in any receipt, and so not in a memo key unless the caller adds them: PATH, PYTHONHASHSEED,
the interpreter beyond sys.version, and the venv's contents beyond host/requirements.lock.
"""
import hashlib
import os
import shutil
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
# Programs that read nothing of the checkout: library probes run at import (platform's `file`,
# archspec's `sysctl`) and openssl, which decrypts the game text from stdin. Each must resolve
# (PATH) to an executable outside the checkout and the venv.
PURE_TOOLS = {'file', 'sysctl', 'openssl'}
# hk-cook actor-bank reads its ents file, .hkpsx/doctor.json and the retail install: it counts
# the binary and doctor.json as read (the retail install is in every caller's key).
COOK = 'host/target/release/hk-cook'
COOK_READS = (COOK, '.hkpsx/doctor.json')
PRELOAD = ['numpy', 'PIL.Image', 'UnityPy', 'UnityPy.export.Texture2DConverter', 'fmod_toolkit',
           'etcpak', 'astc_encoder', 'texture2ddecoder', 'lz4.block', 'brotli', 'cook_receipt_boot']
# Caches of retail facts, and the provenance file the parent updates itself.
IGNORED = {str(ROOT / '.hkpsx' / name) for name in
           ('typetree-cache.json', 'typetree-cache.json.lock', 'provenance.json')}
_STATE = {'reads': {}, 'writes': set(), 'unclean': None, 'busy': False}
# Environment that never changes a memoised answer: the memo's own switches, the worker count and
# build bookkeeping. memo_environment also leaves out the step cache's HK_STEP_* by prefix.
ENV_SKIP = {'HK_COOK_MEMO', 'HK_COOK_MEMO_VERIFY', 'HK_COOK_JOBS', 'HK_REGION_CACHE_HELPER',
            'HK_SOURCE_FINGERPRINT_CHECKED'}


def memo_environment():
    """The HK_ and PSOXIDE_ environment a memo key holds, as sorted (name, value) pairs."""
    return sorted((k, v) for k, v in os.environ.items()
                  if k.startswith(('HK_', 'PSOXIDE_')) and k not in ENV_SKIP and not k.startswith('HK_STEP_'))


def seal(payload):
    """A memo entry file: the sha256 of the payload, then the payload zlib-compressed."""
    import zlib
    return hashlib.sha256(payload).digest() + zlib.compress(payload, 1)


def unseal(blob):
    """The payload of a seal()ed entry; ValueError when it is damaged."""
    import zlib
    payload = zlib.decompress(blob[32:])
    if hashlib.sha256(payload).digest() != blob[:32]:
        raise ValueError('damaged memo entry')
    return payload


def _venvs():
    return tuple({str(ROOT / '.venv') + os.sep, os.path.realpath(sys.prefix) + os.sep})


def _skipped():
    # The build's own step cache traces every Python step into .hkpsx/step-cache/, workers included.
    skipped = tuple(str(ROOT / d) + os.sep for d in ('.venv', '.git', '.hkpsx/cook-memo', '.hkpsx/step-cache'))
    memo = os.environ.get('HK_COOK_MEMO')
    if memo and memo != 'off':
        skipped += (os.path.abspath(memo) + os.sep,)
    return skipped


def file_sha(full):
    try:
        with open(full, 'rb') as stream:
            return hashlib.file_digest(stream, 'sha256').hexdigest()
    except OSError:
        return None


def _track(full):
    return (full.startswith(str(ROOT) + os.sep) and not full.startswith(_skipped()) and full not in IGNORED
            and '__pycache__' not in full and not full.endswith('.tmp'))


def _names_checkout_file(argument, cwd):
    """Whether an argument names a tracked checkout file, as itself or in -xPATH, --opt=PATH or
    scheme:PATH form."""
    candidates = {argument}
    if '=' in argument:
        candidates.add(argument.split('=', 1)[1])
    if argument.startswith('--'):
        candidates.add(argument[2:])
    elif argument.startswith('-'):
        candidates.add(argument[2:])
    if ':' in argument:
        candidates.add(argument.split(':', 1)[1])
    for candidate in candidates:
        if not candidate:
            continue
        full = os.path.abspath(os.path.join(cwd, candidate))
        if _track(full) and os.path.exists(full):
            return True
    return False


def _spawn(event, args):
    """Account for one process start: None when it is fine, else the reason it is not."""
    # Popen: (executable, args, cwd, env); posix_spawn: (path, argv, env).
    argv = args[1]
    if isinstance(argv, (str, bytes, os.PathLike)) or not argv:
        return 'shell'
    argv = [os.fsdecode(a) for a in argv]
    cwd = os.fsdecode(args[2]) if event == 'subprocess.Popen' and args[2] is not None else os.getcwd()
    env = args[3] if event == 'subprocess.Popen' else args[2]
    if os.path.abspath(os.path.join(cwd, argv[0])) == str(ROOT / COOK) and argv[1:2] == ['actor-bank']:
        for rel in COOK_READS:
            full = str(ROOT / rel)
            if full not in _STATE['reads'] and full not in _STATE['writes']:
                _STATE['reads'][full] = file_sha(full)
        return None
    name = os.path.basename(argv[0])
    if name not in PURE_TOOLS:
        return name
    search = (env or {}).get('PATH', (env or {}).get(b'PATH')) if env is not None else os.environ.get('PATH')
    exe = shutil.which(argv[0], path=os.fsdecode(search) if search is not None else None)
    if exe is None:
        return name
    exe = os.path.realpath(exe)
    if exe.startswith((str(ROOT) + os.sep, os.path.realpath(ROOT) + os.sep)) or exe.startswith(_venvs()) or os.path.basename(exe) != name:
        return name
    if any(_names_checkout_file(a, cwd) for a in argv[1:]):
        return name
    return None


def open_kind(mode, flags):
    """(whether the file's content before this open is an input, whether the open writes) for an
    open audit event. Any open that does not truncate or create the file counts its content as
    read first: an append (or an O_WRONLY|O_CREAT open without O_TRUNC) keeps the old bytes, and a
    later read sees them."""
    if isinstance(mode, str):
        return not any(c in mode for c in 'wx'), any(c in mode for c in 'wax+')
    return not flags & os.O_TRUNC, bool(flags & (os.O_WRONLY | os.O_RDWR | os.O_CREAT | os.O_APPEND))


def _hook(event, args):
    if _STATE['busy']:
        return
    _STATE['busy'] = True
    try:
        if event in ('subprocess.Popen', 'os.posix_spawn'):
            reason = _spawn(event, args)
            if reason:
                _STATE['unclean'] = _STATE['unclean'] or reason
        elif event in ('os.system', 'os.exec', 'os.spawn', 'os.fork'):
            _STATE['unclean'] = _STATE['unclean'] or event
        elif event in ('os.rename', 'os.replace'):
            full = os.path.abspath(os.fsdecode(args[1]))
            if _track(full):
                _STATE['writes'].add(full)
        elif event == 'open':
            path, mode, flags = args
            if isinstance(path, (str, bytes, os.PathLike)):
                full = os.path.abspath(os.fsdecode(path))
                if _track(full):
                    input_first, writing = open_kind(mode, flags)
                    if input_first and full not in _STATE['reads'] and full not in _STATE['writes']:
                        _STATE['reads'][full] = file_sha(full)
                    if writing:
                        _STATE['writes'].add(full)
    except Exception:
        _STATE['unclean'] = _STATE['unclean'] or 'hook-error'
    finally:
        _STATE['busy'] = False


def _reset():
    _STATE.update(reads={}, writes=set(), unclean=None, busy=False)


def install():
    """Start recording (cook_receipt_boot, in the forkserver). Each forked child starts with an
    empty receipt; the fork itself counts against the process that forks (os.fork)."""
    sys.addaudithook(_hook)
    os.register_at_fork(after_in_child=_reset)
    _STATE['installed'] = True


def loaded_modules():
    """Every checkout module (host/, tools/) this process imported, with its sha256."""
    found = {}
    for module in list(sys.modules.values()):
        name = getattr(module, '__file__', None)
        if not name or not name.endswith('.py'):
            continue
        path = Path(name).resolve()
        if not path.is_relative_to(ROOT):
            continue
        rel = str(path.relative_to(ROOT))
        if rel.split('/')[0] in ('host', 'tools'):
            found[rel] = file_sha(str(path))
    return found


def traced(target, *args):
    """Run `module:function`(*args) in this worker and return its receipt: result, deps
    {rel: sha256 or None}, written {rel: sha256}, unclean (None or the reason) and seconds."""
    import importlib
    if not _STATE.get('installed'):
        install()  # a spawned worker (run)
    module, name = target.split(':')
    began = time.monotonic()
    result = getattr(importlib.import_module(module), name)(*args)
    seconds = round(time.monotonic() - began, 2)
    _STATE['busy'] = True
    deps = loaded_modules()
    for full, sha in _STATE['reads'].items():
        deps[str(Path(full).relative_to(ROOT))] = sha
    written = {str(Path(full).relative_to(ROOT)): file_sha(full) for full in sorted(_STATE['writes']) if Path(full).is_file()}
    return {'result': result, 'deps': deps, 'written': written, 'unclean': _STATE['unclean'], 'seconds': seconds}


def jobs():
    """Worker processes: HK_COOK_JOBS when set, else all but two cores, at most 8."""
    value = os.environ.get('HK_COOK_JOBS')
    if value:
        return max(1, int(value))
    return max(1, min((os.cpu_count() or 4) - 2, 8))


def run(tasks, workers=None):
    """{key: (target, args)} -> {key: receipt or the exception its worker raised}, each task in its
    own fresh worker, in the order given. A worker killed by a signal breaks the pool: its task and
    those not finished get a BrokenProcessPool."""
    import multiprocessing
    from concurrent.futures import ProcessPoolExecutor
    if not tasks:
        return {}
    if os.environ.get('HK_STEP_TRACE'):
        context = multiprocessing.get_context('spawn')
    else:
        context = multiprocessing.get_context('forkserver')
        context.set_forkserver_preload(PRELOAD)
    out = {}
    # A worker imports only what its task needs: hide the parent's main module from the workers'
    # preparation (multiprocessing.spawn.get_preparation_data), or each would import it again.
    main = sys.modules['__main__']
    hidden = {name: main.__dict__.pop(name) for name in ('__file__',) if name in main.__dict__}
    spec, main.__spec__ = getattr(main, '__spec__', None), None
    try:
        with ProcessPoolExecutor(max_workers=min(workers or jobs(), len(tasks)), mp_context=context, max_tasks_per_child=1) as pool:
            futures = {key: pool.submit(traced, target, *args) for key, (target, args) in tasks.items()}
            for key, future in futures.items():
                try:
                    out[key] = future.result()
                except Exception as error:
                    out[key] = error
    finally:
        main.__dict__.update(hidden)
        main.__spec__ = spec
    return out


class Deps:
    """Whether a receipt's deps still hold. Checkout sources (host/, tools/, shared/, game/, but not
    host/target/) do not change during a build and are hashed once; other files may and are hashed
    on every check."""

    def __init__(self):
        self.stable = {}

    def current(self, rel):
        if rel.split('/')[0] in ('host', 'tools', 'shared', 'game') and not rel.startswith('host/target/'):
            if rel not in self.stable:
                self.stable[rel] = file_sha(str(ROOT / rel))
            return self.stable[rel]
        return file_sha(str(ROOT / rel))

    def hold(self, deps):
        return all(self.current(rel) == sha for rel, sha in deps.items())

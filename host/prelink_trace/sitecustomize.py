"""The cooked inputs of the guest build the prelink runs (host/hk-build/prelink.rs).

The prelink puts this directory on PYTHONPATH and names a directory in HK_PRELINK_TRACE and its
snapshot in HK_PRELINK_TREE, so every Python process of its guest build loads this at start. Each
records the paths under the snapshot's data/ and .hkpsx/ it opened or probed (absent ones too, so a
file that appears later is copied) and the directories it listed (written `dir/`, copied whole),
and writes them to <pid>.txt at exit. Without both variables it does nothing.
"""
import os
import sys


def _install(out_dir, tree):
    import atexit

    tree = os.path.abspath(tree)
    tops = tuple(os.path.join(tree, top) + os.sep for top in ('data', '.hkpsx'))
    seen = set()

    def note(path, listing=False):
        try:
            path = os.path.abspath(os.fsdecode(path))
        except (TypeError, ValueError):
            return
        if path.startswith(tops):
            rel = os.path.relpath(path, tree)
            seen.add(rel + '/' if listing else rel)

    def hook(event, args):
        if event == 'open' and args and isinstance(args[0], (str, bytes, os.PathLike)):
            note(args[0])
        elif event in ('os.listdir', 'os.scandir', 'glob.glob') and args and args[0] is not None:
            note(args[0], listing=True)

    sys.addaudithook(hook)
    real_stat, real_lstat = os.stat, os.lstat

    def stat(path, *args, **kwargs):
        if isinstance(path, (str, bytes, os.PathLike)):
            note(path)
        return real_stat(path, *args, **kwargs)

    def lstat(path, *args, **kwargs):
        if isinstance(path, (str, bytes, os.PathLike)):
            note(path)
        return real_lstat(path, *args, **kwargs)

    os.stat, os.lstat = stat, lstat

    def dump():
        with open(os.path.join(out_dir, f'{os.getpid()}.txt'), 'w') as out:
            out.write(''.join(rel + '\n' for rel in sorted(seen)))

    atexit.register(dump)


if os.environ.get('HK_PRELINK_TRACE') and os.environ.get('HK_PRELINK_TREE'):
    _install(os.environ['HK_PRELINK_TRACE'], os.environ['HK_PRELINK_TREE'])

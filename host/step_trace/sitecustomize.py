"""File trace of one asset step, for the build driver's per-step cache (host/hk-build step_cache.rs).

The driver puts this directory on PYTHONPATH and names a trace directory in HK_STEP_TRACE only
when it runs a step it may later skip, so every Python process of that step (the script and any
worker it spawns, which inherit both) loads this at interpreter start, before the step imports
anything. Without HK_STEP_TRACE it does nothing.

Each process records, through an audit hook and a wrapped os.stat/os.lstat:
- reads: every file it opened for reading that no process of the step had opened for writing
  first, with its sha256 at that moment (or "absent"/"dir"): the step's inputs as they were
  before it ran, read-modify-write files included;
- writes, removals and renames: the step's outputs, which the driver hashes and keeps;
- directory listings (names and entry kinds) and stat probes (absent, dir or file size): what a
  step decides from a file's existence or size without reading it;
- every subprocess. Python children trace themselves; openssl decrypting stdin and `cargo run`
  (whose sources the driver takes from cargo's dep-info) are accounted for; anything else makes
  the step unskippable;
- the repository modules it imported.

It writes <pid>.start when installed and <pid>.json at exit; a .start with no .json (a crashed
worker) leaves the trace incomplete and the driver records no receipt. Reads of the Python
installation, the cook memo, the type tree cache and the retail data directory are not recorded:
the driver keys on the interpreter and locked packages, the memos never change an answer, and
the retail directory is hashed whole by the driver (`HK_STEP_SOURCE`).
"""
import os
import sys


def _install(trace_dir):
    import atexit
    import hashlib
    import json
    import threading

    pid = os.getpid()
    sep = os.sep
    local = threading.local()

    def norm(path):
        return os.path.abspath(os.fsdecode(path))

    ignored = []
    for prefix in {sys.prefix, sys.base_prefix, sys.exec_prefix, sys.base_exec_prefix, trace_dir,
                   os.environ.get('HK_STEP_IGNORE', '')}:
        for part in prefix.split(os.pathsep):
            if part:
                ignored.append(norm(part).rstrip(sep) + sep)
                ignored.append(os.path.realpath(part).rstrip(sep) + sep)
    ignored.append('/dev/')
    ignored = tuple(ignored)
    source = os.environ.get('HK_STEP_SOURCE', '')
    source = tuple(p.rstrip(sep) + sep for p in {source, os.path.realpath(source)} if p) if source else ()
    ignored_names = ('typetree-cache.json',)
    temp_roots = tuple(norm(p).rstrip(sep) + sep for p in
                       {'/tmp', '/private/tmp', '/var/folders', '/private/var/folders',
                        os.environ.get('TMPDIR', '/tmp')})

    reads = {}
    real_stat, real_lstat = os.stat, os.lstat
    writes = []
    written = set()
    removed = set()
    rmtrees = []
    lists = {}
    probes = {}
    spawns = []
    unskippable = []
    untraced = []
    writes_log = os.path.join(trace_dir, 'writes.log')
    shared = {'offset': 0, 'paths': set()}

    def from_popen():
        frame = sys._getframe(1)
        while frame is not None:
            if frame.f_code.co_name == '_execute_child' and frame.f_globals.get('__name__') == 'subprocess':
                return True
            frame = frame.f_back
        return False

    def skip(path):
        return (path.startswith(ignored) or path.startswith(source) or '__pycache__' in path
                or path.endswith('.pyc') or path.endswith(ignored_names))

    def shared_writes():
        try:
            with open(writes_log, 'rb') as log:
                log.seek(shared['offset'])
                data = log.read()
        except FileNotFoundError:
            return shared['paths']
        end = data.rfind(b'\n') + 1
        shared['offset'] += end
        shared['paths'].update(os.fsdecode(line) for line in data[:end].split(b'\n') if line)
        return shared['paths']

    def state(path):
        try:
            with open(path, 'rb') as stream:
                return hashlib.file_digest(stream, 'sha256').hexdigest()
        except FileNotFoundError:
            return 'absent'
        except IsADirectoryError:
            return 'dir'
        except NotADirectoryError:
            return 'absent'
        except PermissionError:
            return 'unreadable'

    def note_write(path):
        if path in written:
            return
        written.add(path)
        writes.append(path)
        fd = os.open(writes_log, os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o644)
        try:
            os.write(fd, os.fsencode(path) + b'\n')
        finally:
            os.close(fd)

    def note_read(path):
        if path in reads or path in written or path in shared_writes():
            return
        reads[path] = state(path)
        if path.endswith('.json') and len(reads[path]) == 64:
            try:
                size = real_stat(path).st_size
            except OSError:
                return
            if size >= BIG_JSON:
                big[path] = {'sha': reads[path], 'size': size, 'opens': 0, 'loads': 0, 'keys': set()}

    # A big JSON report (data/regions.json is 128 MB) is keyed on the top-level members a step
    # used, not its whole bytes, when every read of it in a process went into json.loads and the
    # parsed object was used only through member access: an asset step that needs the scene list
    # is not rerun because an actor row changed. The object handed back records which members
    # were read; anything that sees all of it (items(), values(), copying, pickling, printing,
    # comparing) marks the file as wholly read, and listing the member names keys the name set.
    BIG_JSON = 1 << 20
    WHOLE, NAMES = '\0whole', '\0names'
    big = {}

    class Tracked(dict):
        __slots__ = ('_seen',)
        __hash__ = None

        def __init__(self, value, seen):
            dict.__init__(self, value)
            self._seen = seen

        def __getitem__(self, key):
            self._seen.add(key)
            return dict.__getitem__(self, key)

        def get(self, key, default=None):
            self._seen.add(key)
            return dict.get(self, key, default)

        def __contains__(self, key):
            self._seen.add(key)
            return dict.__contains__(self, key)

        def pop(self, key, *default):
            self._seen.add(key)
            return dict.pop(self, key, *default)

        def setdefault(self, key, default=None):
            self._seen.add(key)
            return dict.setdefault(self, key, default)

        def __iter__(self):
            self._seen.add(NAMES)
            return dict.__iter__(self)

        def keys(self):
            self._seen.add(NAMES)
            return dict.keys(self)

        def __len__(self):
            self._seen.add(NAMES)
            return dict.__len__(self)

        def __reversed__(self):
            self._seen.add(NAMES)
            return dict.__reversed__(self)

        def _whole(self):
            self._seen.add(WHOLE)

        def items(self):
            self._whole()
            return dict.items(self)

        def values(self):
            self._whole()
            return dict.values(self)

        def copy(self):
            self._whole()
            return dict(dict.items(self))

        def popitem(self):
            self._whole()
            return dict.popitem(self)

        def __eq__(self, other):
            self._whole()
            return dict.__eq__(self, other)

        def __ne__(self, other):
            self._whole()
            return dict.__ne__(self, other)

        def __repr__(self):
            self._whole()
            return dict.__repr__(self)

        __str__ = __repr__

        def __or__(self, other):
            self._whole()
            return dict(dict.items(self)) | other

        def __ror__(self, other):
            self._whole()
            return other | dict(dict.items(self))

        def __reduce_ex__(self, protocol):
            # Pickles and copies as the plain dict it stands for.
            self._whole()
            return (dict, (dict(dict.items(self)),))

        def __reduce__(self):
            return self.__reduce_ex__(2)

    real_loads = json.loads

    def loads(text, *args, **kwargs):
        value = real_loads(text, *args, **kwargs)
        if not big or type(value) is not dict or args or any(v is not None for v in kwargs.values()):
            return value
        if getattr(local, 'busy', False):
            return value
        for info in big.values():
            if info['size'] != len(text):
                continue
            data = text if isinstance(text, (bytes, bytearray)) else text.encode('utf-8', 'surrogatepass')
            if len(data) == info['size'] and hashlib.sha256(data).hexdigest() == info['sha']:
                info['loads'] += 1
                return Tracked(value, info['keys'])
        return value

    json.loads = loads

    def classify(executable, args):
        argv = [os.fsdecode(a) for a in args] if isinstance(args, (list, tuple)) else [os.fsdecode(args)]
        program = os.path.basename(os.fsdecode(executable) if executable else argv[0])
        if os.path.realpath(executable or argv[0]) in {os.path.realpath(sys.executable)} or program.startswith('python'):
            return {'kind': 'python', 'argv': argv}
        if program == 'openssl' and argv[1:2] == ['enc']:
            import shutil
            found = shutil.which(os.fsdecode(executable) if executable else argv[0])
            return {'kind': 'openssl', 'argv': argv, 'program': os.path.realpath(found) if found else None}
        # platform.architecture() asks file(1) about the interpreter: covered by the context key.
        if program == 'file' and argv[1:] and all(
                a.startswith('-') or os.path.realpath(a).rstrip(sep) + sep in ignored
                or os.path.realpath(a).startswith(ignored) for a in argv[1:]):
            return {'kind': 'interpreter-query', 'argv': argv}
        # archspec (imported with the packages) reads the CPU's identity: the same machine
        # answers the same, and no step's bytes depend on it.
        if program == 'sysctl' and all(a in ('-i', '-n') or (a.startswith(('machdep.', 'hw.')) and '=' not in a)
                                       for a in argv[1:]):
            return {'kind': 'interpreter-query', 'argv': argv}
        if program == 'uname' and all(a.startswith('-') for a in argv[1:]):
            return {'kind': 'interpreter-query', 'argv': argv}
        if program == 'cargo' and argv[1:2] == ['run']:
            return {'kind': 'cargo-run', 'argv': argv}
        return None

    def hook(event, args):
        if getattr(local, 'busy', False):
            return
        local.busy = True
        try:
            if event == 'open':
                path, mode, flags = args
                if not isinstance(path, (str, bytes, os.PathLike)):
                    return
                path = norm(path)
                if skip(path):
                    return
                # open(dir, opener=...) (tempfile.NamedTemporaryFile) names the directory; the
                # opener's own os.open reports the file it creates.
                try:
                    import stat as stat_module
                    if stat_module.S_ISDIR(real_stat(path).st_mode):
                        return
                except OSError:
                    pass
                if isinstance(mode, str):
                    write = any(c in mode for c in 'wax+')
                    read = 'r' in mode or '+' in mode
                else:
                    access = flags & (os.O_RDONLY | os.O_WRONLY | os.O_RDWR)
                    write = access != os.O_RDONLY or bool(flags & (os.O_CREAT | os.O_TRUNC | os.O_APPEND))
                    read = access != os.O_WRONLY
                if read:
                    note_read(path)
                    if path in big:
                        big[path]['opens'] += 1
                if write:
                    note_write(path)
            elif event == 'os.rename':
                src, dst = norm(args[0]), norm(args[1])
                if args[2] not in (None, -1) or args[3] not in (None, -1):
                    unskippable.append(f'rename relative to a directory descriptor: {src}')
                if not skip(src):
                    removed.add(src)
                if not skip(dst):
                    note_write(dst)
            elif event == 'os.remove':
                if args[1] not in (None, -1):
                    unskippable.append(f'removal relative to a directory descriptor: {args[0]!r}')
                    return
                path = norm(args[0])
                if not skip(path):
                    removed.add(path)
            elif event == 'shutil.rmtree':
                path = norm(args[0])
                if not skip(path):
                    rmtrees.append(path)
            elif event in ('os.listdir', 'os.scandir'):
                path = args[0]
                if path is None:
                    path = '.'
                if isinstance(path, int):
                    unskippable.append('listing of a directory descriptor')
                    return
                path = norm(path)
                if skip(path) or path in lists or path in written:
                    return
                entries = []
                try:
                    with os.scandir(path) as it:
                        for entry in it:
                            kind = ('l' if entry.is_symlink() else 'd' if entry.is_dir(follow_symlinks=False)
                                    else 'f' if entry.is_file(follow_symlinks=False) else 'o')
                            entries.append(entry.name + '\0' + kind)
                    lists[path] = hashlib.sha256('\n'.join(sorted(entries)).encode('utf-8', 'surrogateescape')).hexdigest()
                except FileNotFoundError:
                    lists[path] = 'absent'
                except NotADirectoryError:
                    lists[path] = 'absent'
            elif event == 'subprocess.Popen':
                executable, argv, cwd, env = args
                spawn = classify(executable, argv)
                environment = os.environ if env is None else env
                if spawn is None:
                    unskippable.append(f'subprocess {argv!r}'[:300])
                    # Whole, for the host test runner's check of what a before-cook test ran.
                    whole = [argv] if isinstance(argv, (str, bytes)) else list(argv)
                    untraced.append({'argv': [os.fsdecode(a) for a in whole], 'cwd': norm(cwd) if cwd else os.getcwd()})
                elif spawn['kind'] == 'python' and environment.get('HK_STEP_TRACE') != trace_dir:
                    unskippable.append(f'Python subprocess without the trace: {argv!r}'[:300])
                else:
                    spawn['cwd'] = norm(cwd) if cwd else os.getcwd()
                    spawn['target_dir'] = environment.get('CARGO_TARGET_DIR')
                    spawns.append(spawn)
            elif event == 'os.posix_spawn' and from_popen():
                # subprocess.Popen launching through posix_spawn (Linux with glibc 2.34+; macOS
                # forks instead): the launch was already recorded whole by its subprocess.Popen event.
                pass
            elif event in ('os.system', 'os.exec', 'os.posix_spawn', 'os.spawn', 'os.fork', 'os.forkpty'):
                unskippable.append(f'{event} {args!r}'[:300])
        except Exception as error:
            unskippable.append(f'trace error on {event}: {error!r}'[:300])
        finally:
            local.busy = False


    def probe(path):
        if isinstance(path, int):
            return
        try:
            full = norm(path)
        except TypeError:
            return
        if skip(full) or full in probes or full in reads or full in written:
            return
        if getattr(local, 'busy', False):
            return
        local.busy = True
        try:
            if full in shared_writes():
                return
            try:
                info = real_stat(full)
            except OSError:
                probes[full] = 'absent'
                return
            import stat as stat_module
            if stat_module.S_ISDIR(info.st_mode):
                probes[full] = 'dir'
            elif stat_module.S_ISREG(info.st_mode):
                probes[full] = f'file:{info.st_size}'
            else:
                probes[full] = 'other'
        finally:
            local.busy = False

    def stat(path, *args, **kwargs):
        probe(path)
        return real_stat(path, *args, **kwargs)

    def lstat(path, *args, **kwargs):
        probe(path)
        return real_lstat(path, *args, **kwargs)

    os.stat, os.lstat = stat, lstat

    def finish():
        local.busy = True
        modules = {}
        for module in list(sys.modules.values()):
            path = getattr(module, '__file__', None)
            if not path:
                continue
            path = norm(path)
            if not skip(path) and path not in reads and path not in written:
                modules[path] = state(path)
        record = {'pid': pid, 'ppid': os.getppid(), 'argv': sys.argv, 'reads': reads, 'modules': modules,
                  'writes': writes, 'removed': sorted(removed - written), 'rmtree': rmtrees, 'lists': lists, 'probes': probes, 'spawns': spawns,
                  'unskippable': unskippable, 'untraced': untraced,
                  'json_reads': {path: {'sha': info['sha'], 'keys': sorted(info['keys'])} for path, info in big.items()
                                 if info['loads'] and info['loads'] == info['opens'] and WHOLE not in info['keys']},
                  'temp_writes': [p for p in writes if p.startswith(temp_roots)]}
        temp = os.path.join(trace_dir, f'{pid}.json.tmp')
        with open(temp, 'w') as out:
            json.dump(record, out)
        os.replace(temp, os.path.join(trace_dir, f'{pid}.json'))

    with open(os.path.join(trace_dir, f'{pid}.start'), 'w') as marker:
        marker.write(' '.join(sys.argv))
    atexit.register(finish)
    sys.addaudithook(hook)


_trace = os.environ.get('HK_STEP_TRACE')
if _trace:
    _install(_trace)
del _trace

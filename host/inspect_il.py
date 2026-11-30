"""Local-only CIL inspection of selected installed types (no execution)."""
import argparse,json
from pathlib import Path
import dnfile
from dncil.cil.body.reader import read_method_body_from_bytes
from dncil.clr.token import Token
from source import ROOT

def inspect(assembly,types):
    """The CIL of every method of `types` in `assembly`, as text.

    Parsing Assembly-CSharp.dll costs every process that asks (items.py, shops.py, the gate
    reader behind each Scene) tens of seconds under load, and the answer is a pure function of
    the assembly's bytes, the type names and this code: it is kept in the cook memo (host/quantize.py
    memo_root, il/) by those, with the locked packages and the Python version."""
    import hashlib,os,sys
    from quantize import memo_root
    root=memo_root()
    if root is None:return _inspect(assembly,types)
    digest=hashlib.sha256(b'HKIL1')
    for part in (Path(assembly).read_bytes(),'\n'.join(sorted(types)).encode(),Path(__file__).read_bytes(),
                 (ROOT/'host/requirements.lock').read_bytes(),sys.version.encode()):
        digest.update(hashlib.sha256(part).digest())
    key=digest.hexdigest();path=root/'il'/key[:2]/key
    try:
        text=path.read_text()
        try:os.utime(path)
        except OSError:pass
        return text
    except OSError:pass
    text=_inspect(assembly,types)
    path.parent.mkdir(parents=True,exist_ok=True)
    temp=path.with_name(f'{key}.{os.getpid()}.tmp');temp.write_text(text);temp.replace(path)
    return text


def _inspect(assembly,types):
    pe=dnfile.dnPE(str(assembly)); tables=pe.net.mdtables
    def operand(v):
        if not isinstance(v,Token):return str(v)
        if v.table==0x70:return repr(pe.net.user_strings.get(v.rid).value)
        table=tables.tables.get(v.table)
        if table:
            row=table.rows[v.rid-1]
            return str(getattr(row,'Name',getattr(row,'TypeName',v)))
        return str(v)
    lines=[]
    for t in tables.TypeDef.rows:
        if str(t.TypeName) not in types:continue
        for m in t.MethodList:
            method=m.row
            if not method.Rva:continue
            body=read_method_body_from_bytes(pe.get_data(method.Rva,100000))
            lines.append(f'\n{t.TypeName}::{method.Name} RVA={method.Rva:x}')
            lines.extend(f'{i.offset:04x} {i.opcode.name:16} {operand(i.operand)}' for i in body.instructions)
    return '\n'.join(lines)
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('types',nargs='+');p.add_argument('--assembly',default='Assembly-CSharp.dll');a=p.parse_args()
    d=Path(json.load(open(ROOT/'.hkpsx/doctor.json'))['installs'][0]['data_directory'])
    out=ROOT/'.hkpsx'/('il-'+a.assembly+'.txt');out.write_text(inspect(d/'Managed'/a.assembly,a.types));print(out)

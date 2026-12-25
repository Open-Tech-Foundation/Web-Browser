"""Lays out pages that are made to be deep, wide or slow, as SPEC section 11 says.

Each has to be laid out, or to end with the error of a limit, within the time and the memory
below. A crash, a hang or more memory is a failure. Prints what each page took.

    python3 -I scripts/check-hostile.py [WORD]     only pages with the word in their name
"""

import concurrent.futures
import os
import resource
import subprocess
import sys

# In seconds. On our machine none takes half of it, so that a slower one passes too.
MOST_TIME = 25
# In MiB: 1 GiB for the layout, 512 MiB for the styles, and the document and its text.
MOST_MEMORY = 2048
# So many pages at the same time, for which there has to be memory.
AT_ONCE = 3

# Pages that hang, and what they wait for. One that ends comes off the list.
WAITING = {
    "spans-in-one-line": "Fonts: the time for a line grows with the square of its inline boxes",
}

# How some must end, to notice if a limit is no longer reached.
ENDS = {
    "text-16M": "layout: Work",
    "grid-lines": "layout: Work",
    "abs-static-deep": "layout: Memory",
    "css-vars-many": "style: Memory",
    "css-many-rules": "style: Work",
    "css-vars-wide": "style: Memory",
    "plain-1M": "laid out",
}


def deep(style, times, inside="x"):
    return f'<div style="{style}">' * times + inside


# fmt: off
PAGES = {
    'plain-1M': '<p>'*990000,
    'text-16M': 'word '*3000000,
    'text-unbroken-10M': 'a'*10000000,
    'text-unbroken-break': '<div style="width:50px;word-break:break-all">'+'a'*3000000,
    'text-min0': '<div style="width:0">'+'a b '*500000,
    'text-pre': '<pre>'+'a\n'*1000000,
    'text-rtl': '<p dir=rtl>'+'אב '*1000000,
    'text-mixed-bidi': '<p>'+'א a 1 '*500000,
    'text-isolates': '<p>'+'<bdi dir=rtl>'*1000+'<br>a'*300000,
    'text-overrides': '<pre>'+'<bdo dir=rtl>'*200+'a\n'*1000000,
    'text-combining': '<p>a'+'\u0301'*1000000,
    'text-soft-hyphens': '<div style="width:100px">'+'a\u00ad'*1000000,
    'text-justify': '<div style="text-align:justify;width:60px">'+'a b c '*300000,
    'spans-in-one-line': '<p>'+'<span style="padding:1px">a</span>'*200000,
    'spans-wrapped': '<p>'+'<span style="padding:1px">a</span> '*200000,
    'spans-nested': '<p>'+'<span style="padding:1px">'*1000+'a '*200000,
    'inline-blocks': '<p>'+'<b style="display:inline-block">a</b>'*150000,
    'br': '<p>'+'<br>'*900000,
    'floats-many': '<p style="float:left;width:30px;height:9px"></p>'*100000,
    'floats-tall': '<p style="float:left;width:1px;height:99999px"></p><p>'*50000,
    'floats-stairs': ''.join(f'<p style="float:left;width:{i%700}px;height:{1+i%97}px"></p>' for i in range(100000)),
    'floats-text': '<p style="float:left;width:3px;height:9px"></p>a '*60000,
    'floats-nested': '<div style="float:left;padding:1px"><p style="float:right">x</p>'*500,
    'floats-clear': '<p style="float:left;height:5px;width:5px"></p><div style="clear:both;margin:3px 0"></div>'*80000,
    'table-wide': '<table><tr>'+'<td>a'*300000,
    'table-long': '<table>'+'<tr><td>a<td>b'*150000,
    'table-spans': '<table>'+('<tr>'+'<td colspan=1000 rowspan=65534>'*10)*3000,
    'table-spans2': '<table>'+''.join('<tr>'+''.join(f'<td colspan={1+(i*j)%1000} rowspan={1+(i+j)%500}>a' for j in range(30)) for i in range(3000)),
    'table-nested': '<table><tr><td>'*200+'a',
    'table-nested-pc': '<table style="width:50%;height:50%"><tr><td style="height:50%;width:30%">'*200+'a',
    'table-collapse': '<table style="border-collapse:collapse">'+('<tr>'+'<td style="border:1px solid">'*300)*700,
    'table-cols': '<table>'+'<col span=1000>'*5000+'<tr><td>',
    'grid-many': '<div style="display:grid">'+'<i>a</i>'*200000,
    'grid-lines': '<div style="display:grid;grid:repeat(10000,1px)/repeat(10000,1px)">'+'<i style="grid-area:auto/auto/span 9000/span 9000"></i>'*20000,
    'grid-dense': '<div style="display:grid;grid-auto-flow:dense;grid-template-columns:repeat(100,1px)">'+''.join(f'<i style="grid-column:span {1+i*7%99};grid-row:span {1+i%50}"></i>' for i in range(60000)),
    'grid-nested': deep('display:grid;grid-template-columns:1fr auto',1000),
    'grid-nested-pc': deep('display:grid;height:50%;align-items:baseline',1000,'<img style="max-height:50%">'),
    'grid-fr': '<div style="display:grid;grid-template-columns:repeat(5000,minmax(min-content,1fr))">'+''.join(f'<i style="grid-column:{1+i%4000}/span {2+i%900}">a</i>' for i in range(20000)),
    'flex-many': '<div style="display:flex;flex-wrap:wrap">'+'<i style="flex:1 1 30px">a</i>'*200000,
    'flex-shrink': '<div style="display:flex">'+''.join(f'<i style="flex:{i} {i} 30px;min-width:{i%50}px;max-width:{i%90}px">a</i>' for i in range(100000)),
    'flex-nested': deep('display:flex',1000),
    'flex-nested-col': deep('display:flex;flex-direction:column;height:50%',1000),
    'flex-nested-mix': '<div style="display:flex"><div style="display:flex;flex-direction:column">'*500+'x',
    'mix-nested': '<div style="display:flex"><div style="display:grid;height:50%"><table><tr><td style="height:50%">'*150+'x',
    'shrink-nested': deep('display:inline-block',1000),
    'shrink-nested-f': deep('float:left;width:fit-content;min-width:min-content;max-width:max-content',1000),
    'abs-many': '<div style="position:relative">'+'<i style="position:absolute;inset:1px">a</i>'*200000,
    'abs-nested': deep('position:absolute;inset:1px',1000),
    'abs-static-deep': '<div>'*900+'<i style="position:absolute">a</i>'*150000,
    'abs-inline': '<p><span style="position:relative">'+'a <i style="position:absolute;left:0"></i>'*80000,
    'rel-spans-deep': '<span style="position:relative;left:1px">'*900+'<img>'*100000,
    'margins-deep': deep('margin:5px 0',1000)+'<p>'*200000,
    'margins-clear': '<div style="float:left;height:9px;width:9px"></div>'+deep('margin:5px 0;clear:left',1000),
    'fmt-copies': '<p><b><i><u><s><em><font><big>'*20000,
    'huge-values': '<div style="width:9e99px;height:calc(1e30px*1e30);padding:1e20px;margin:-1e30px">a'*500,
    'percent-chain': deep('width:300%;padding:200%;margin:200%',1000),
    'contents-deep': deep('display:contents',1000,'<i>a</i>'*200000),
    'css-many-rules': '<style>'+''.join(f'*{{width:{i}px}}' for i in range(20000))+'</style>'+'<p>'*20000,
    'css-many-classes': '<style>'+''.join(f'.a{i}{{width:{i}px}}' for i in range(200000))+'</style>'+'<p class=a5>'*50000,
    'css-has': '<style>'+':has(b){color:red}'*200+'</style>'+'<div>'*900+'<p>'*50000,
    'css-not-nest': '<style>'+'a '*2000+'b{color:red}'*10+'</style>'+'<div>'*900+'<b>'*100,
    'css-desc': '<style>'+'div '*500+'b{color:red}</style>'+'<div>'*900+'<b></b>'*50000,
    'css-nth': '<style>'+':nth-last-child(2n+1 of p):nth-child(3n of :not(i)){color:red}'*100+'</style>'+'<p></p>'*50000,
    'css-vars-many': '<div style="'+''.join(f'--a{i}:{i};' for i in range(5000))+'">'+'<p style="--b:1"></p>'*50000,
    'css-vars-grow': '<style>*{'+'--a0:x x x x;'+''.join(f'--a{i}:var(--a{i-1}) var(--a{i-1});' for i in range(1,40))+'}</style>'+'<p>'*20000,
    'css-vars-each': '<style>*{'+'--a0:x x x x;'+''.join(f'--a{i}:var(--a{i-1}) var(--a{i-1});' for i in range(1,12))+'width:var(--a11)}</style>'+'<p>'*50000,
    'css-distinct': ''.join(f'<p style="width:{i}px;color:#{i:06x};font-size:{i%9999/99}px;grid-row:{i+1};flex:{i}">' for i in range(300000)),
    'css-long-lists': '<style>.a{grid-template-columns:'+'1px '*50000+'}.b{grid-template-columns:'+'2px '*50000+'}</style>'+''.join(f'<p class={"ab"[i%2]} style="grid-auto-rows:{i}px">' for i in range(50000)),
    'css-fonts-list': '<style>p{font-family:'+','.join(f'f{i}' for i in range(20000))+'}</style>'+'<p>a'*20000,
    'css-one-attr': '<p style="'+'width:1px;'*1000000+'">',
    'css-nested': '<style>'+'a{'*100000+'</style><p>',
    'css-nest-mult': '<style>'+'a,b,c,d{'*30+'color:red'+'}'*30+'</style>'+'<a><b><c><d>'*200,
    'css-pseudo': '<style>'+''.join(f'p::before{{width:{i}px}}p::after{{width:{i}px}}' for i in range(2000))+'</style>'+'<p>'*20000,
    'css-layers': '<style>'+''.join(f'@layer a{i}{{*{{width:{i}px}}}}' for i in range(5000))+'*{width:revert-layer}</style>'+'<p>'*5000,
    'css-parens': '<style>p{width:'+'calc('*100000+'</style><p>',
    'css-attr-sel': '<style>'+'[title*=aaaaaaaaaaaaaaaaaaaab]{color:red}'*500+'</style>'+('<p title='+'a'*2000+'>')*5000,
    'css-vars-wide': '<style>p{--w:'+'a '*30000+';'+''.join(f'--v{n}:var(--w);' for n in range(20000))+'}</style><p>',
    'css-vars-chain': '<style>p{'+''.join(f'--v{n}:var(--v{n+1});' for n in range(20000))+'}</style>'+'<p>'*2000,
    'css-same-rules': '<style>'+'p{border:0;font:0 a;margin:0;padding:0}'*20000+'</style>'+'<p>'*2000,
}
# fmt: on


def limit():
    # Address space, which is more than what is used.
    most = (MOST_MEMORY + 1024) << 20
    resource.setrlimit(resource.RLIMIT_AS, (most, most))


def run(name):
    """What happened, and the problem if there is one."""
    program = "target/release/examples/hostile"
    time = 5 if name in WAITING else MOST_TIME
    try:
        done = subprocess.run([program], input=PAGES[name].encode(), capture_output=True,
                              timeout=time, preexec_fn=limit)
    except subprocess.TimeoutExpired as error:
        stages = (error.stdout or b"").decode().split("\n")
        return stages, f"takes more than {time} seconds"
    stages = done.stdout.decode().strip().split("\n")
    if done.returncode != 0:
        return stages, f"ends with {done.returncode}: {done.stderr.decode().strip()[:200]}"
    memory = int(stages[-1].split("\t")[3])
    return stages, f"takes {memory} MiB" if memory > MOST_MEMORY else None


def main():
    os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
    subprocess.run(["cargo", "build", "-q", "--release", "--locked", "-p", "otf-browser-page",
                    "--example", "hostile"], check=True)
    word = sys.argv[1] if len(sys.argv) > 1 else ""
    names = [name for name in PAGES if word in name]
    problems = 0
    with concurrent.futures.ThreadPoolExecutor(AT_ONCE) as pool:
        for name, (stages, problem) in zip(names, pool.map(run, names)):
            end = "nothing"
            parts = [stage.split("\t") for stage in stages if stage.count("\t") == 3]
            if parts:
                stage, end, time, memory = parts[-1]
                end = "laid out" if stage == "free" else f"{stage}: {end}"
                print(f"{name:22} {end:16} {time:>6} ms {memory:>5} MiB")
            if name in WAITING:
                if problem is None:
                    print(f"✗ {name} ends now: take it off the list")
                    problems += 1
                else:
                    print(f"  {name} {problem}, as we know: {WAITING[name]}")
            elif problem is None and end != ENDS.get(name, end):
                print(f"✗ {name} should end with {ENDS[name]}")
                problems += 1
            elif problem is not None:
                print(f"✗ {name} {problem}")
                problems += 1
    print(f"{len(names)} hostile pages, {problems} problems")
    sys.exit(1 if problems else 0)


if __name__ == "__main__":
    main()

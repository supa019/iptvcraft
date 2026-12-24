'use strict';
// Shows a README as a local page that looks like GitHub. Usage: node checks/readme-preview.cjs <README.md> <preview.html> <marked.esm.js>
const fs=require('node:fs'),path=require('node:path'),[readme,out,lib]=process.argv.slice(2).map(f=>path.resolve(f));(async()=>{const {marked}=await import(require('node:url').pathToFileURL(lib));
const seen={},id=t=>{const s=t.replace(/<[^>]+>/g,'').replace(/&[a-z]+;/g,'').toLowerCase().replace(/[^\p{L}\p{N} _-]/gu,'').trim().replace(/ /g,'-');return seen[s]===undefined?(seen[s]=0,s):s+'-'+ ++seen[s];};
let html=marked.parse(fs.readFileSync(readme,'utf8'),{gfm:true});
html=html.replace(/<h([1-6])>(.*?)<\/h\1>/g,(_,n,t)=>`<h${n} id="${id(t)}">${t}</h${n}>`).replace(/<blockquote>\s*<p>\[!(NOTE|IMPORTANT|TIP|WARNING|CAUTION)\]\s*/g,(_,k)=>`<blockquote class="alert ${k.toLowerCase()}"><p class="kind">${k[0]+k.slice(1).toLowerCase()}</p><p>`).replace(/<table>/g,'<div class="wide"><table>').replace(/<\/table>/g,'</table></div>');
const base=path.relative(path.dirname(out),path.dirname(readme)).replaceAll('\\','/');if(base)html=html.replace(/(src|srcset)="(?!https?:|data:)/g,`$1="${base}/`).replace(/href="(?!https?:|#|mailto:)/g,`href="${base}/`);
fs.writeFileSync(out,`<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>README preview</title><style>
:root{color-scheme:light;--bg:#fff;--fg:#1f2328;--dim:#59636e;--line:#d1d9e0;--soft:#f6f8fa;--link:#0969da;--note:#0969da;--imp:#8250df}
:root.dark{color-scheme:dark;--bg:#0d1117;--fg:#f0f6fc;--dim:#9198a1;--line:#3d444d;--soft:#151b23;--link:#4493f8;--note:#4493f8;--imp:#ab7df8}
body{margin:0;background:var(--bg);color:var(--fg);font:16px/1.5 -apple-system,"Segoe UI","Noto Sans",Helvetica,Arial,sans-serif}
main{max-width:830px;margin:24px auto 80px;padding:32px;border:1px solid var(--line);border-radius:6px;box-sizing:border-box}
#bar{position:sticky;top:0;display:flex;gap:12px;align-items:center;padding:8px 16px;background:var(--soft);border-bottom:1px solid var(--line);font-size:14px;z-index:1}#bar button{font:inherit;padding:4px 12px;border:1px solid var(--line);border-radius:6px;background:var(--bg);color:var(--fg);cursor:pointer}
h1,h2,h3{line-height:1.25;margin:24px 0 16px;font-weight:600;scroll-margin-top:56px}h1{font-size:2em}h1,h2{padding-bottom:.3em;border-bottom:1px solid var(--line)}h2{font-size:1.5em}h3{font-size:1.25em}
a{color:var(--link);text-underline-offset:.2rem}p,ul,ol,blockquote,pre,.wide,details{margin:0 0 16px}ul,ol{padding-left:2em}li+li{margin-top:.25em}img{max-width:100%;box-sizing:content-box}
.wide{overflow-x:auto}table{border-collapse:collapse;width:max-content;max-width:100%}td,th{padding:6px 13px;border:1px solid var(--line)}tr:nth-child(2n){background:var(--soft)}
code{padding:.2em .4em;border-radius:6px;background:#818b981f;font:85% ui-monospace,Consolas,monospace}pre{padding:16px;border-radius:6px;background:var(--soft);overflow:auto}pre code{padding:0;background:none}
blockquote{padding:0 1em;border-left:.25em solid var(--line);color:var(--dim)}blockquote p:last-child{margin:0}.alert{padding:8px 16px;color:var(--fg)}.alert.note{border-color:var(--note)}.alert.important{border-color:var(--imp)}.kind{font-weight:500;margin-bottom:8px}.note .kind{color:var(--note)}.important .kind{color:var(--imp)}
summary{cursor:pointer}@media(max-width:700px){main{margin:0;border:0;padding:16px}}
</style><div id="bar"><b>README preview</b><button onclick="document.documentElement.classList.toggle('dark')">Light / dark</button></div><main>${html}</main><script>if(matchMedia('(prefers-color-scheme:dark)').matches)document.documentElement.classList.add('dark')</script></html>`);
})();

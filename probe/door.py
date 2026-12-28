import json,os,re,subprocess,sys,time,urllib.request,urllib.error,pathlib
from playwright.sync_api import sync_playwright
KIND,IMAGE=sys.argv[1],sys.argv[2]; DOOR='ghcr.io/lemonfiber/door@sha256:4ff6d9b0f1bcceeb28f8b8d5436b4a3f70949b3cf33a0ede2670ed447534601b'
PW='Probe-owner-1'; KEY='probe-door-key'; BAD=[]; AUTH='MediaBrowser Client="probe", Device="probe", DeviceId="probe", Version="1.0"'
def sh(*a,ok=True):
    r=subprocess.run(a,capture_output=True,text=True)
    if ok and r.returncode: raise SystemExit(f'{a}: {r.stderr[-900:]}')
    return r.stdout.strip()
def held(what,ok,why=''):
    print(('HELD  ' if ok else 'BROKEN'),what,'' if ok else str(why)[:400],flush=True)
    if not ok: BAD.append(what)
def call(base,m,p,body=None,**h):
    q=urllib.request.Request(base+p,method=m,data=None if body is None else json.dumps(body).encode(),headers={'Content-Type':'application/json',**{k.replace('_','-'):v for k,v in h.items()}})
    if m=='POST' and body is None: q.data=b''
    try:
        with urllib.request.urlopen(q,timeout=30) as r: return r.status,r.read().decode('utf8','replace')
    except urllib.error.HTTPError as e: return e.code,e.read().decode('utf8','replace')
    except Exception as e: return 0,str(e)
sh('docker','network','create','probe'); sh('docker','run','-d','--name','server','--network','probe','-p','127.0.0.1:18096:8096',IMAGE)
S='http://127.0.0.1:18096'; D='http://127.0.0.1:28096'; C='http://127.0.0.1:28081'
for _ in range(150):
    if call(S,'GET','/Startup/User')[0]==200: break
    time.sleep(1)
conf=pathlib.Path('/tmp/doorconf'); conf.mkdir(); state=pathlib.Path('/tmp/doorstate'); state.mkdir(); state.chmod(0o777)
sh('openssl','req','-x509','-newkey','ec','-pkeyopt','ec_paramgen_curve:prime256v1','-nodes','-days','3','-subj','/CN=door','-keyout',str(conf/'key.pem'),'-out',str(conf/'certificate.pem')); (conf/'lemonfiber.key').write_text(KEY); [f.chmod(0o644) for f in conf.iterdir()]
sh('docker','run','-d','--name','door','--network','probe','-v',f'{conf}:/config:ro','-v',f'{state}:/state','-p','127.0.0.1:28096:8096','-p','127.0.0.1:28081:8081',DOOR)
time.sleep(4); print(sh('docker','ps','-a','--format','{{.Names}} {{.Status}}'))
held('before it holds a guard the door lets nothing through',call(D,'GET','/Startup/User')[0]==503)
text=pathlib.Path('conformance/media.serve@1/declared-answers.json').read_text(); answer=json.loads(text)
def find(x):
    if isinstance(x,dict):
        if 'refused' in x and 'live' in x: return x
        for v in x.values():
            f=find(v)
            if f: return f
declared=find(answer); assert declared,'no declaration'
def guard(declared):
    r=call(C,'POST','/lemonfiber/stream.guard/v1/guard',{'guarded':{'declared':declared,'upstream':'http://server:8096','adapter':'http://server:8096','proxy':'172.31.255.254','pass':'http://server:8096'}},Authorization=f'Bearer {KEY}'); print('guard',r[0],r[1][:300]); return r[0] in(200,204)
ROADS=[('GET','/Startup/User'),('POST','/Startup/User'),('GET','/startup/configuration'),('POST','/emby/Startup/Complete'),('GET','/MediaBrowser/STARTUP/FirstUser'),('GET','/Startup'),('GET','/%53tartup/User'),('GET','//Startup/User'),('GET','/web/../Startup/User')]
def stranger(): return {f'{m} {p}':call(D,m,p,{'Name':'stranger','Password':'stranger-1'} if m=='POST' else None)[0] for m,p in ROADS}
before=dict(declared,refused=[r for r in declared['refused'] if 'Startup' not in r]); held('the door takes the declaration as it was',guard(before))
r=call(D,'GET','/Startup/User')[0]; held('CONTROL: as it was, a stranger reaches the first setup',r==200,r)
held('the door takes the declaration as it is now',guard(declared))
got=stranger(); print('before setup',got); held('BEFORE SETUP a stranger is refused on every road',all(400<=s<500 for s in got.values()),got)
held('and what was there stays reachable',call(D,'GET','/System/Info/Public')[0]==200)
u=json.loads(call(S,'GET','/Startup/User')[1]); print('first user',{k:v for k,v in u.items() if k!='Password'}); held('nobody was made administrator',u.get('Name')!='stranger',u)
held('lemonfiber sets it up past the door',call(S,'POST','/Startup/User',{'Name':'operator','Password':PW})[0]<300 and call(S,'POST','/Startup/Complete')[0]<300)
got=stranger(); print('after setup',got); held('AFTER SETUP a stranger is refused on every road',all(400<=s<500 for s in got.values()),got)
r=call(D,'POST','/Users/AuthenticateByName',{'Username':'operator','Pw':PW},X_Emby_Authorization=AUTH); held('somebody signs in through the door',r[0]==200,r)
FIELDS="()=>[...document.querySelectorAll('input')].map(e=>[e.type,e.id,e.className,e.offsetParent!==null])"
CARD="""()=>[...document.querySelectorAll('.cardText')].map(e=>{let c=[],n=e;while(n&&n!==document.body){c.push(n.tagName+'.'+String(n.className).slice(0,60));n=n.parentElement}let r=e.getBoundingClientRect(),t=document.elementFromPoint(r.x+r.width/2,r.y+r.height/2);return [e.textContent,c.slice(0,6),t&&t.tagName+'.'+t.className]})"""
def by_page(base,p):
    """somebody signing in on the server's own web page at `base`: what was asked, where it ended"""
    asked=[]; said=[]; b=p.chromium.launch(); page=b.new_page(); page.on('response',lambda r: asked.append((r.status,r.url.split('?')[0].replace(base,'')))); page.on('requestfailed',lambda r: asked.append((999,r.url.split('?')[0].replace(base,'')+' '+str(r.failure))))
    page.on('console',lambda m: said.append((m.type,m.text[:200])) if m.type in('error','warning') else None); page.on('pageerror',lambda e: said.append(('pageerror',str(e)[:300])))
    page.goto(base+'/web/index.html',wait_until='domcontentloaded',timeout=90000)
    try: page.wait_for_load_state('networkidle',timeout=30000)
    except Exception: print('  never idle')
    page.wait_for_timeout(3000); name=page.locator('#txtManualName:visible, .txtUserName:visible, input[type=text]:visible').first; secret=page.locator('input[type=password]:visible, #txtManualPassword:visible, .txtPassword:visible').first
    def shown(what):
        for _ in range(16):
            if (name.count() and name.is_visible()) or (secret.count() and secret.is_visible()): return True
            page.wait_for_timeout(500)
        return False
    print('  cards',page.evaluate(CARD))
    ways=[('Manual Login by its card',lambda: page.locator('.card, button, .itemAction').filter(has_text=re.compile('manual',re.I)).last.click(timeout=5000)),('Manual Login by its icon',lambda: (lambda x: page.mouse.click(x['x']+x['width']/2,x['y']-70))(page.get_by_text('Manual Login').last.bounding_box())),('Manual Login by the keyboard',lambda: page.evaluate("()=>{let e=[...document.querySelectorAll('.card,button,[tabindex]')].filter(e=>/manual/i.test(e.textContent)).pop();e.focus();e.click()}")),('the card of operator',lambda: page.locator('.card, button').filter(has_text='operator').last.click(timeout=5000))]
    way='the form was there at once'
    try:
        for what,how in ways:
            if shown(what): break
            way=what
            try: how(); print('  pressed',what)
            except Exception as e: print('  could not press',what,str(e)[:200].replace(chr(10),' '))
        there=shown(way); print('  form:',there,'after',way,'at',page.url,page.evaluate(FIELDS))
        if there:
            if name.count() and name.is_visible(): name.fill('operator')
            secret.fill(PW); page.keyboard.press('Enter')
            for _ in range(45):
                if any('authenticatebyname' in u.lower() for s,u in asked if s==200): break
                page.wait_for_timeout(1000)
            page.wait_for_timeout(6000)
    except Exception as e: print('  page:',str(e)[:500])
    page.screenshot(path='page.png' if base==D else 'direct.png',full_page=True); print('  address',page.url,'shows',repr(page.inner_text('body')[:200])); print('  said',said[:12]); url=page.url; b.close(); return asked,url,way
with sync_playwright() as p:
    print('--- the page straight from the server'); straight,at,_=by_page(S,p); print('  signed in:',any(s==200 for s,u in straight if 'authenticatebyname' in u.lower()),at)
    print('--- the page through the door'); asked,url,way=by_page(D,p)
sign=[(s,u) for s,u in asked if 'authenticatebyname' in u.lower()]; held('the web page signs somebody in through the door',any(s==200 for s,_ in sign),sign or asked[-8:])
print('the way in was:',way); held('and gets past the sign-in page','login' not in url.lower() and 'startup' not in url.lower(),url)
first=[(s,u) for s,u in asked if 'startup/' in u.lower() and '/web/' not in u.lower()]; print('what the page itself asked of the first setup:',first); refused=[(s,u) for s,u in asked if s>=400]; print('what was refused to the page:',refused)
print('BROKEN:',BAD); sys.exit(1 if BAD else 0)

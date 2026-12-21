# Audit de sécurité : toutes les routes de l'API sans session → 401, passerelle, rôles, force brute.
# Usage : lancer l'API en mode dev (voir README), compte admin/motdepasse, app « demo » sur :9999, puis python3 security_audit.py
import re,glob,subprocess,json,sys,urllib.request
routes=[]
for f in glob.glob('' + __import__('os').path.join(__import__('os').path.dirname(__import__('os').path.abspath(__file__)), '..', 'backend', 'src', '*.rs') + ''):
    s=open(f).read()
    for m in re.finditer(r'\.route\(\s*"([^"]+)"\s*,\s*((?:[^()]|\([^()]*(?:\([^()]*\))*[^()]*\))+?)\)\s*(?=\n|\.route|\.merge|\.layer|$)', s):
        path, h = m.group(1), m.group(2)
        methods=set(re.findall(r'\b(get|post|put|delete)\(', h))
        routes.append((path, sorted(methods), f.split('/')[-1]))
PUBLIC={('/setup/status','get'),('/setup','post'),('/auth/login','post'),('/health','get'),
        # liens publics (404 tant que l'admin ne les active pas, puis mot de passe/expiration)
        ('/public/s/:id','get'),('/public/s/:id/unlock','post'),('/public/s/:id/dl','get'),
        # association entre NAS : protégée par un code à usage unique de 15 min
        ('/cluster/peer/join','post')}
bad=[];n=0
for path,methods,f in routes:
    p=re.sub(r':[a-z_]+','1',path)
    for meth in methods:
        n+=1
        url='http://127.0.0.1:8080/api'+p
        extra=[]
        if path in('/terminal',) or path.endswith('/vnc'):
            extra=['-H','Connection: Upgrade','-H','Upgrade: websocket','-H','Sec-WebSocket-Version: 13','-H','Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==']
        code=subprocess.run(['curl','-s','-o','/dev/null','-w','%{http_code}','-X',meth.upper(),'-H','content-type: application/json','-d','{}',*extra,url],capture_output=True,text=True).stdout
        # avec un cookie volé / forgé et un jeton bidon
        code2=subprocess.run(['curl','-s','-o','/dev/null','-w','%{http_code}','-X',meth.upper(),'-H','Authorization: Bearer abc','-H','content-type: application/json','-d','{}',url],capture_output=True,text=True).stdout
        pub=(path,meth) in PUBLIC
        if not pub and (code!='401' or code2!='401'):
            bad.append((meth.upper(),path,code,code2,f))
print(f"{n} combinaisons route/méthode testées, {len(PUBLIC)} publiques attendues")
for b in bad: print("PROBLÈME",b)
print("OK" if not bad else "ÉCHEC")

# ---------------- contrôles supplémentaires
import subprocess as sp, json, sqlite3
def c(*a): return sp.run(['curl','-s',*a],capture_output=True,text=True).stdout
def code(*a): return c('-o','/dev/null','-w','%{http_code}',*a)
res=[]
def check(name, ok): res.append((name, ok)); print(('✔ ' if ok else '✘ ')+name)
check("POST /setup refusé une fois le NAS configuré (403)", code('-XPOST','-H','content-type: application/json','-d','{"username":"pirate","password":"12345678"}','http://127.0.0.1:8080/api/setup')=='403')
tok=json.loads(c('-XPOST','-H','content-type: application/json','-d','{"username":"admin","password":"motdepasse"}','http://127.0.0.1:8080/api/auth/login'))['token']
check("jeton valide en ?token= refusé sur l'API normale", code(f'http://127.0.0.1:8080/api/auth/me?token={tok}')=='401')
check("jeton valide en ?token= accepté seulement pour un téléchargement", code(f'http://127.0.0.1:8080/api/files/download?path=/tmp/nbdata/x&token={tok}') in ('404','200'))
check("cookie de session refusé par l'API (anti-CSRF)", code('-b',f'nb_token={tok}','http://127.0.0.1:8080/api/auth/me')=='401')
check("passerelle sans connexion → 401", code('http://127.0.0.1:8090/app/demo/')=='401')
check("passerelle avec faux cookie → 401", code('-b','nb_token=deadbeef','http://127.0.0.1:8090/app/demo/')=='401')
check("passerelle chemin direct sans connexion → 401", code('-b','nb_app=demo','http://127.0.0.1:8090/static/x.js')=='401')
check("passerelle WebSocket sans connexion → 401", code('-H','Connection: Upgrade','-H','Upgrade: websocket','-H','Sec-WebSocket-Version: 13','-H','Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==','http://127.0.0.1:8090/app/wsapp/x')=='401')
check("passerelle avec session admin → 200", code('-b',f'nb_token={tok}','http://127.0.0.1:8090/app/demo/')=='200')
# compte non-admin
c('-XPOST','-H',f'Authorization: Bearer {tok}','-H','content-type: application/json','-d','{"username":"bob","password":"motdepasse","role":"user"}','http://127.0.0.1:8080/api/users')
tb=json.loads(c('-XPOST','-H','content-type: application/json','-d','{"username":"bob","password":"motdepasse"}','http://127.0.0.1:8080/api/auth/login'))['token']
db=sqlite3.connect('/tmp/nbdata/.nasbyoni/nasbyoni.db'); db.execute("UPDATE apps SET access='admin' WHERE id='demo'"); db.commit()
check("utilisateur simple → app réservée aux admins : 403", code('-b',f'nb_token={tb}','http://127.0.0.1:8090/app/demo/')=='403')
check("utilisateur simple → conteneur hors boutique : 403", code('-b',f'nb_token={tb}','http://127.0.0.1:8090/app/nimportequoi/')=='403')
db.execute("UPDATE apps SET access='users' WHERE id='demo'"); db.commit()
check("utilisateur simple → app ouverte à tous : 200", code('-b',f'nb_token={tb}','http://127.0.0.1:8090/app/demo/')=='200')
check("utilisateur simple → API d'admin (liste des comptes) : 403", code('-H',f'Authorization: Bearer {tb}','http://127.0.0.1:8080/api/users')=='403')
check("utilisateur simple → terminal root : 403", code('-H',f'Authorization: Bearer {tb}','-H','Connection: Upgrade','-H','Upgrade: websocket','-H','Sec-WebSocket-Version: 13','-H','Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==','http://127.0.0.1:8080/api/terminal')=='403')
# après déconnexion, le jeton ne marche plus
c('-XPOST','-H',f'Authorization: Bearer {tb}','http://127.0.0.1:8080/api/auth/logout')
check("jeton révoqué après déconnexion → 401", code('-H',f'Authorization: Bearer {tb}','http://127.0.0.1:8080/api/auth/me')=='401')
check("passerelle avec jeton révoqué → 401", code('-b',f'nb_token={tb}','http://127.0.0.1:8090/app/demo/')=='401')
# en-têtes
h=c('-I','http://127.0.0.1:8080/')
check("en-têtes de sécurité sur l'interface", 'x-frame-options: SAMEORIGIN' in h.lower().replace('sameorigin','SAMEORIGIN') and 'nosniff' in h)
# force brute
codes=[code('-XPOST','-H','content-type: application/json','-d','{"username":"admin","password":"mauvais"}','http://127.0.0.1:8080/api/auth/login') for _ in range(10)]
check(f"force brute bloquée après 8 essais (429) : {codes[-3:]}", codes[-1]=='429')
check("même le bon mot de passe est bloqué pendant le verrouillage", code('-XPOST','-H','content-type: application/json','-d','{"username":"admin","password":"motdepasse"}','http://127.0.0.1:8080/api/auth/login')=='429')
print("RÉSULTAT :", "TOUT EST OK" if all(o for _,o in res) else "PROBLÈMES")

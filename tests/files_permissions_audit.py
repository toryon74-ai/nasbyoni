# Audit des droits sur les fichiers pour un compte non administrateur (API en mode dev requise).
import subprocess as sp, json, sqlite3, os
def c(*a): return sp.run(['curl','-s',*a],capture_output=True,text=True).stdout
def code(*a): return c('-o','/dev/null','-w','%{http_code}',*a)
os.makedirs('/tmp/nbdata/Partage',exist_ok=True); os.makedirs('/tmp/nbdata/Prive',exist_ok=True); open('/tmp/nbdata/Prive/secret.txt','w').write('x')
db=sqlite3.connect('/tmp/nbdata/.nasbyoni/nasbyoni.db')
db.execute("DELETE FROM shares"); db.execute("INSERT INTO shares(name,path,smb,ro_users,rw_users) VALUES('Partage','/tmp/nbdata/Partage',1,'[]','[]')"); db.execute("INSERT INTO shares(name,path,smb,ro_users,rw_users) VALUES('Prive','/tmp/nbdata/Prive',1,'[]','[\"admin\"]')"); db.commit()
ta=json.loads(c('-XPOST','-H','content-type: application/json','-d','{"username":"admin","password":"motdepasse"}','http://127.0.0.1:8080/api/auth/login'))['token']
c('-XPOST','-H',f'Authorization: Bearer {ta}','-H','content-type: application/json','-d','{"username":"bob","password":"motdepasse","role":"user"}','http://127.0.0.1:8080/api/users')
tb=json.loads(c('-XPOST','-H','content-type: application/json','-d','{"username":"bob","password":"motdepasse"}','http://127.0.0.1:8080/api/auth/login'))['token']
B=['-H',f'Authorization: Bearer {tb}']
ok=True
def check(n,v):
    global ok; ok&=v; print(('✔ ' if v else '✘ ')+n)
check("bob voit uniquement ses partages", [r['name'] for r in json.loads(c(*B,'http://127.0.0.1:8080/api/files/roots'))]==['Partage'])
check("bob lit le partage ouvert à tous", code(*B,'http://127.0.0.1:8080/api/files/list?path=/tmp/nbdata/Partage')=='200')
check("bob ne peut pas lister le partage privé (403)", code(*B,'http://127.0.0.1:8080/api/files/list?path=/tmp/nbdata/Prive')=='403')
check("bob ne peut pas télécharger un fichier privé (403)", code(f'http://127.0.0.1:8080/api/files/download?path=/tmp/nbdata/Prive/secret.txt&token={tb}')=='403')
check("bob ne peut pas parcourir /DATA entier (403)", code(*B,'http://127.0.0.1:8080/api/files/list?path=/tmp/nbdata')=='403')
check("bob ne peut pas remonter avec ../ (403)", code(*B,'http://127.0.0.1:8080/api/files/list?path=/tmp/nbdata/Partage/../Prive')=='403')
check("personne n'accède à /DATA/.nasbyoni (base, mots de passe)", code('-H',f'Authorization: Bearer {ta}','http://127.0.0.1:8080/api/files/list?path=/tmp/nbdata/.nasbyoni')=='403')
for path in ['/docker/containers','/docker/containers/x','/vms','/cloud','/backups','/network','/storage/disks','/isos','/system/services','/firewall','/users',
             '/power','/quotas','/storage/ramcache','/remotes','/nasbackup','/nasbackup/snapshots','/vms/templates',
             '/docker/info','/apps/demo/settings','/speedtest/internet','/docker/containers/x/spec','/docker/containers/x/top','/images',
             '/apps/demo/snapshots','/apps/autoupdate','/cluster','/trash/config','/notify/config']:
    check(f"bob (non admin) → {path} : 403", code(*B,'http://127.0.0.1:8080/api'+path)=='403')
for path,body in [('/network/connections','{"kind":"bond","ifname":"bond0"}'),('/remotes','{"name":"x","kind":"smb","host":"1.2.3.4","share":"a"}'),
                  ('/remotes/discover','{}'),('/vms/templates/deploy','{"template":"debian13","name":"x"}'),('/nasbackup/run','{}'),
                  ('/nasbackup/restore','{"kind":"config","item":"nasbyoni-config-x"}'),('/storage/disks/vda/bench','{}'),('/storage/pools/x/cache','{"devices":[],"mode":"writethrough"}'),
                  ('/quotas/enable','{"volume":"x"}'),('/docker/containers/new','{}'),('/speedtest/internet','{}'),('/docker/prune/what','{"what":"images"}'),('/images/mount','{}'),('/power/disks/vda/sleep','{}'),
                  ('/apps/demo/snapshots','{}'),('/cluster/invite','{}'),('/cluster/join','{"url":"http://1.2.3.4","code":"x"}'),('/cluster/vms/x/migrate','{"target":"x"}'),
                  ('/trash/empty','{}'),('/setup/wizard','{}')]:
    check(f"bob (non admin) → POST {path} : 403", code(*B,'-XPOST','-H','content-type: application/json','-d',body,'http://127.0.0.1:8080/api'+path)=='403')
check("bob ne voit pas la miniature d'un fichier privé (403)", code(f'http://127.0.0.1:8080/api/files/thumb?path=/tmp/nbdata/Prive/secret.txt&token={tb}')=='403')
check("aperçu : un SVG piégé est servi en texte brut (pas de script)", 'text/plain' in c('-sD-','-o','/dev/null',f'http://127.0.0.1:8080/api/files/download?path=/tmp/nbdata/Partage/x.svg&inline=true&token={ta}').lower())
check("miniature : ?token= refusé ailleurs que sur les fichiers", code(f'http://127.0.0.1:8080/api/remotes?token={ta}')=='401')
check("bob ne peut pas activer les liens publics (403)", code(*B,'-XPUT','-H','content-type: application/json','-d','{"enabled":true}','http://127.0.0.1:8080/api/links/config')=='403')
check("bob ne voit pas la corbeille du partage privé", 'Prive' not in c(*B,'http://127.0.0.1:8080/api/trash'))
check("bob ne peut pas restaurer un élément d'un autre (403)", code(*B,'-XPOST','-H','content-type: application/json','-d','{"share":"Partage","user":"admin","rel":"x"}','http://127.0.0.1:8080/api/trash/restore')=='403')
check("dossier .corbeille inaccessible par le gestionnaire de fichiers (403)", code('-H',f'Authorization: Bearer {ta}','http://127.0.0.1:8080/api/files/list?path=/tmp/nbdata/Partage/.corbeille')=='403')
check("lien public : 404 tant que la fonction est coupée", code('http://127.0.0.1:8080/api/public/s/aaaaaaaaaaaaaaaaaaaaaa')=='404')
check("routes entre NAS : jeton de session refusé (401)", code('-H',f'Authorization: Bearer {ta}','http://127.0.0.1:8080/api/cluster/peer/status')=='401')
check("routes entre NAS : faux jeton refusé (401)", code('-H','x-cluster-token: '+'0'*64,'-XPUT','--data-binary','x','http://127.0.0.1:8080/api/cluster/peer/vm-upload?vm=a&file=b')=='401')
print("RÉSULTAT :", "TOUT EST OK" if ok else "PROBLÈMES")

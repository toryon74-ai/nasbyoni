# Test réel du pare-feu dans des espaces réseau Linux isolés (root requis, pyroute2).
# Usage : python3 firewall_netns_test.py  (après : nasbyoni-api --print-firewall > /tmp/fw.nft)
import subprocess, time, os
from pyroute2 import netns, NetNS, IPRoute
for n in ('nas','lan','ctr'):
    try: netns.remove(n)
    except Exception: pass
    netns.create(n)
ip=IPRoute()
ip.link('add', ifname='vlan', kind='veth', peer='vnas'); ip.link('add', ifname='vc', kind='veth', peer='vh')
for ifn,ns in (('vlan','lan'),('vnas','nas'),('vc','ctr'),('vh','nas')):
    ip.link('set', index=ip.link_lookup(ifname=ifn)[0], net_ns_fd=ns)
def cfg(nsname, steps):
    with NetNS(nsname) as n:
        for s in steps: s(n)
def up(n, ifn): n.link('set', index=n.link_lookup(ifname=ifn)[0], state='up')
def addr(n, ifn, a, p): n.addr('add', index=n.link_lookup(ifname=ifn)[0], address=a, prefixlen=p)
cfg('lan',[lambda n: addr(n,'vlan','192.168.1.50',24), lambda n: up(n,'vlan'), lambda n: up(n,'lo'),
           lambda n: n.route('add', dst='172.17.0.0/16', gateway='192.168.1.10')])
def nas_setup(n):
    addr(n,'vnas','192.168.1.10',24); up(n,'vnas'); up(n,'lo')
    n.link('add', ifname='docker0', kind='bridge'); addr(n,'docker0','172.17.0.1',16); up(n,'docker0')
    n.link('set', index=n.link_lookup(ifname='vh')[0], master=n.link_lookup(ifname='docker0')[0]); up(n,'vh')
cfg('nas',[nas_setup])
cfg('ctr',[lambda n: addr(n,'vc','172.17.0.2',16), lambda n: up(n,'vc'), lambda n: up(n,'lo'), lambda n: n.route('add', dst='0.0.0.0/0', gateway='172.17.0.1')])
def X(ns, *cmd, **kw): return subprocess.run(['nsenter', f'--net=/var/run/netns/{ns}', *cmd], **kw)
X('nas','sysctl','-qw','net.ipv4.ip_forward=1')
X('nas','nft','-f','-',input=b'table ip dockernat {\n chain pre {\n type nat hook prerouting priority dstnat;\n tcp dport 8096 dnat to 172.17.0.2:80\n tcp dport 8097 dnat to 172.17.0.2:81\n }\n chain post {\n type nat hook postrouting priority srcnat;\n oifname "vnas" masquerade\n }\n}\n')
procs=[subprocess.Popen(['nsenter',f'--net=/var/run/netns/{ns}','python3','-m','http.server',str(p),'--bind','0.0.0.0'],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL) for ns,p in (('nas',80),('nas',8090),('nas',8123),('ctr',80),('ctr',81))]
time.sleep(1.5)
def t(src,url,label):
    ok = X(src,'curl','-s','-m','2','-o','/dev/null',url).returncode==0
    print(f"  {label:38s}: {'OUVERT' if ok else 'BLOQUÉ'}")
def suite():
    t('lan','http://192.168.1.10/','interface web :80')
    t('lan','http://192.168.1.10:8090/','passerelle des apps :8090')
    t('lan','http://192.168.1.10:8123/','app en mode host :8123')
    t('lan','http://192.168.1.10:8096/','port publié d\'un conteneur :8096')
    t('lan','http://172.17.0.2/','IP interne du conteneur')
print("SANS pare-feu :"); suite()
X('nas','nft','-f','/tmp/fw.nft',check=True)
print("AVEC le pare-feu nasbyoni :"); suite()
rs=open('/tmp/fw.nft').read().replace('ct original proto-dst { 53, 30050, 32400 }','ct original proto-dst { 53, 8096, 30050, 32400 }')
X('nas','nft','-f','-',input=rs.encode(),check=True)
print("Après « accès direct » sur 8096 uniquement :")
t('lan','http://192.168.1.10:8096/','port publié :8096 (exception)'); t('lan','http://192.168.1.10:8097/','autre port publié :8097')
print("Le NAS (passerelle) joint toujours le conteneur :"); t('nas','http://172.17.0.2/','NAS -> conteneur')
print("Le conteneur joint toujours le NAS / Internet :"); t('ctr','http://192.168.1.10/','conteneur -> NAS')
for p in procs: p.kill()
for n in ('nas','lan','ctr'): netns.remove(n)

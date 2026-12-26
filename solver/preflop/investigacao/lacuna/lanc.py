import os, sys, json, subprocess
from base import CONFIG, AQUI
ids = json.load(open(f"{CONFIG}/nos-curados-6max.json"))
g = int(sys.argv[1])
grupos = [ids[0:2] + ids[51:55], ids[2:5] + ids[5:14], ids[14:30], ids[30:51]]
subprocess.run([sys.executable, os.path.join(AQUI, "mc6no.py"), "40", "1000"] + grupos[g])

import os
import ssl
import urllib.request

tls = os.environ.get("STUDIO3D_HTTPS") == "1" or os.environ.get("STUDIO3D_TLS_CERT")
ctx = ssl._create_unverified_context() if tls else None     # our own certificate, on this machine
urllib.request.urlopen(f"{'https' if tls else 'http'}://127.0.0.1:8765/health", timeout=4, context=ctx)

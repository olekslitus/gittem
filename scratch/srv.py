import sys,os
from http.server import *
root,port,latest=sys.argv[1],int(sys.argv[2]),sys.argv[3]
class H(SimpleHTTPRequestHandler):
    def log_message(s,*a): pass
    def do_HEAD(s): s.go(False)
    def do_GET(s): s.go(True)
    def go(s,body):
        if s.path=='/latest': s.send_response(302); s.send_header('location','/tag/v'+latest); s.end_headers(); return
        if s.path.startswith('/tag/'): s.send_response(200); s.send_header('content-length','0'); s.end_headers(); return
        f=root+s.path
        if not os.path.isfile(f): s.send_response(404); s.send_header('content-length','0'); s.end_headers(); return
        d=open(f,'rb').read(); s.send_response(200); s.send_header('content-length',str(len(d))); s.end_headers()
        if body: s.wfile.write(d)
ThreadingHTTPServer(('0.0.0.0',port),H).serve_forever()

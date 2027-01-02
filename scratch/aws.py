import json,sys
from http.server import *
V={"DEVELOPMENT_MAPS_KEY":"invented-maps-7f3","DEVELOPMENT_DB_URL":"postgres://u:p@localhost/x","PRODUCTION_MAPS_KEY":"invented-prod-91"}
class H(BaseHTTPRequestHandler):
    def log_message(s,*a): pass
    def do_POST(s):
        b=json.loads(s.rfile.read(int(s.headers.get('content-length',0))) or b'{}'); op=s.headers.get('x-amz-target','').split('.')[-1]
        print(op,b.get('SecretId'),file=sys.stderr,flush=True)
        e=lambda n:{"ARN":"arn:aws:secretsmanager:us-east-1:000000000000:secret:"+n,"Name":n}
        if op=='ListSecrets': r={"SecretList":[e(n) for n in V]}
        elif op=='GetSecretValue':
            n=b['SecretId'].split(':')[-1]; r={**e(n),"SecretString":V[n],"VersionId":"1"*32}
        elif op=='BatchGetSecretValue': r={"SecretValues":[{**e(n),"SecretString":V[n]} for n in [x.split(':')[-1] for x in b['SecretIdList']]],"Errors":[]}
        else: r={"UserId":"A","Account":"000000000000","Arn":"arn:aws:sts::000000000000:user/t"}
        o=json.dumps(r).encode(); s.send_response(200); s.send_header('content-type','application/x-amz-json-1.1'); s.send_header('content-length',str(len(o))); s.end_headers(); s.wfile.write(o)
ThreadingHTTPServer(('127.0.0.1',int(sys.argv[1])),H).serve_forever()

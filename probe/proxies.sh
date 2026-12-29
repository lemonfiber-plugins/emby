#!/bin/bash
# What a proxy writes in its log of a link that holds a secret: with the service behind it up, down, and gone half-way.
set -u
CADDY=ghcr.io/lemonfiber/caddy@sha256:e641298cacac2ddd107f4929f3d66a502dacc034a950154e651c7679081823a9
TRAEFIK=docker.io/library/traefik@sha256:1b619d8d1a5b81c0669c88bb131d09e8fbf578f5105e6d4bc516121ef7db0a09
docker network create house >/dev/null
chmod -R a+rX probe
mkdir -p state && chmod 777 state
for proxy in caddy traefik; do
  docker rm -f proxy seerr >/dev/null 2>&1
  if [ $proxy = caddy ]; then
    docker run -d --name proxy --network house -p 127.0.0.1:18443:8443 -p 127.0.0.1:18080:8080 -v "$PWD/probe/caddy.json:/etc/caddy/caddy.json:ro" --entrypoint caddy "$CADDY" run --config /etc/caddy/caddy.json >/dev/null
  else
    docker run -d --name proxy --network house -p 127.0.0.1:18443:8443 -p 127.0.0.1:18080:8080 -v "$PWD/probe/traefik.toml:/etc/traefik/traefik.toml:ro" -v "$PWD/probe/dynamic.toml:/etc/traefik/dynamic.toml:ro" "$TRAEFIK" >/dev/null
  fi
  sleep 8
  ask() {
    secret=$1; way=$2
    for path in "/invitation/$secret" "/invitation/$secret?x=1"; do
      echo "SEEN $proxy $way: https $(curl -sk -m 15 -o /dev/null -w '%{http_code}' --resolve requests.home.local:18443:127.0.0.1 "https://requests.home.local:18443$path") http $(curl -s -m 15 -o /dev/null -w '%{http_code}' -H 'Host: requests.home.local' "http://127.0.0.1:18080$path")"
    done
    curl -sk -m 15 -o /dev/null -X POST -d "secret=$secret" --resolve requests.home.local:18443:127.0.0.1 "https://requests.home.local:18443/invitation/$secret"
    sleep 1
    echo "SEEN $proxy $way: the secret stands $(docker logs proxy 2>&1 | grep -c "$secret") times in its log"
    docker logs proxy 2>&1 | grep "$secret" | head -2 | sed 's/^/SEEN line: /'
  }
  ask "gone-$proxy-0123456789" "service not there"
  docker run -d --name seerr --network house docker.io/library/python:3.13-alpine python3 -c '
import http.server
class H(http.server.BaseHTTPRequestHandler):
    def answer(self):
        self.send_response(200); self.send_header("Content-Length","2"); self.end_headers(); self.wfile.write(b"ok")
    do_GET=do_POST=answer
http.server.HTTPServer(("",5055),H).serve_forever()' >/dev/null
  sleep 5
  ask "up-$proxy-0123456789" "service up"
  docker rm -f seerr >/dev/null
  docker run -d --name seerr --network house docker.io/library/python:3.13-alpine python3 -c '
import socket
s=socket.socket(); s.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1); s.bind(("",5055)); s.listen()
while True:
    c,_=s.accept(); c.recv(100); c.close()' >/dev/null
  sleep 5
  ask "cut-$proxy-0123456789" "service hangs up half-way"
  docker logs proxy 2>&1 | tail -5 | cut -c1-600
done

#!/bin/sh
# certbot deploy hook: install to /etc/letsencrypt/renewal-hooks/deploy/ (chmod 755).
# Adjust the nginx binary path for panel-managed installs.
nginx -t && nginx -s reload

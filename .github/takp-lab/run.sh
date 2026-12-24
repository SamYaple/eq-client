#!/bin/bash
# Runs inside a network namespace that has only the loopback device.
cd "$1"
ip link set lo up
ip -brief addr
mkdir -p logs shared
mariadbd-safe --user=mysql --bind-address=127.0.0.1 > logs/maria.log 2>&1 &
for _ in $(seq 60); do mariadb -h127.0.0.1 -upeq -ppeqpass peq -e 'select 1' > /dev/null 2>&1 && break; sleep 1; done
mariadb -h127.0.0.1 -upeq -ppeqpass peq -e 'select count(*) items from items; select count(*) spells from spells_new; select version() v'
./shared_memory > logs/out-shared_memory.txt 2>&1; echo "shared_memory: $?"
./loginserver > logs/out-login.txt 2>&1 & sleep 3
./world > logs/out-world.txt 2>&1 & sleep 6
./queryserv > logs/out-queryserv.txt 2>&1 &
./ucs > logs/out-ucs.txt 2>&1 &
for i in 1 2 3 4 5 6; do ./zone > logs/out-zone$i.txt 2>&1 & done
sleep 12
pgrep -a 'loginserver|world|zone|ucs|queryserv'
echo "== the driver"
if [ "$PART" = whole ]; then
  LAB_PREPARE=1 ./takp-lab > logs/prepare.txt 2>&1; echo "prepared: $?"; cut -c1-300 logs/prepare.txt
  timeout 1500 ./live plays_a_private_server --ignored --nocapture --test-threads=1 > logs/driver.txt 2>&1; echo "whole client: $?"
else
  timeout 1500 ./takp-lab > logs/driver.txt 2>&1; echo "driver: $?"
fi
cut -c1-420 logs/driver.txt
sleep 2
pgrep -a 'loginserver|world|zone|ucs|queryserv'

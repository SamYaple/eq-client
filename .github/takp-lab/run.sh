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
# What a line of its own does to every datagram: 35 ms and three in a hundred
# lost for a bad line, or what the part asks for.
line=${LAB_LINE:-${LAB_ROUGH:+delay 35ms loss 3%}}
if [ -n "$line" ]; then
  # The database and the servers' own connections, all TCP, stay as they are.
  # MariaDB marks its packets as bulk, which the usual map puts into the
  # third band.
  tc qdisc add dev lo root handle 1: prio priomap 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 &&
    tc qdisc add dev lo parent 1:3 handle 30: netem limit 100000 $line &&
    tc filter add dev lo protocol ip parent 1:0 prio 3 u32 match ip protocol 17 0xff flowid 1:3
  if [ $? != 0 ]; then
    echo "no netem here: only lost datagrams, no delay"
    nft add table inet rough
    nft add chain inet rough input '{ type filter hook input priority 0 ; }'
    nft add rule inet rough input meta l4proto udp numgen random mod 1000 '<' 30 counter drop
  fi
  tc qdisc show dev lo; nft list ruleset
  before=$(date +%s%N)
  mariadb -h127.0.0.1 -upeq -ppeqpass peq -N -e "$(for _ in $(seq 100); do echo 'select 1;'; done)" > /dev/null
  echo "a hundred questions to the database: $(( ($(date +%s%N) - before) / 1000000 )) ms"
fi
if [ -n "$LAB_ROUGH" ]; then
  # Every datagram that arrives, for the sessions that break off.
  tcpdump -Z root -i lo -B 65536 -s 0 -w /srv/lab/udp.pcap udp > logs/out-tcpdump.txt 2>&1 &
  recording=$!
  sleep 1
fi
echo "== the driver"
if [ "$PART" = whole ]; then
  LAB_PREPARE=1 ./takp-lab > logs/prepare.txt 2>&1; echo "prepared: $?"; cut -c1-300 logs/prepare.txt
  timeout 1500 ./live plays_a_private_server --ignored --nocapture --test-threads=1 > logs/driver.txt 2>&1; echo "whole client: $?"
else
  timeout 1500 ./takp-lab > logs/driver.txt 2>&1; echo "driver: $?"
fi
cut -c1-${LAB_WIDTH:-420} logs/driver.txt
if [ -n "$LAB_ROUGH" ]; then
  tc -s qdisc show dev lo; nft list ruleset
  kill -INT "$recording"; sleep 2; cat logs/out-tcpdump.txt; ls -la /srv/lab/udp.pcap
  echo "== WHAT WENT OVER THE WIRE"
  python3 -I "$TRACE" /srv/lab/udp.pcap logs/driver.txt . 2>&1
fi
sleep 2
pgrep -a 'loginserver|world|zone|ucs|queryserv'

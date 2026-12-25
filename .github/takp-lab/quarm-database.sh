#!/bin/bash
# Fills the database of the private Quarm server from the public dump.
# usage: quarm-database.sh <the server's sources>
server=$1
mkdir -p /tmp/dump && cd /tmp/dump || exit 1
tar xzf "$server"/utils/sql/database_full/quarm_2026-10-25-22_33.tar.gz && find . -name '*.sql' -exec ls -la {} +
mkdir -p /run/mysqld && chown mysql:mysql /run/mysqld
service mariadb start; sleep 3
mariadb -e "CREATE DATABASE peq; CREATE USER 'peq'@'127.0.0.1' IDENTIFIED BY 'peqpass'; CREATE USER 'peq'@'localhost' IDENTIFIED BY 'peqpass'; GRANT ALL ON *.* TO 'peq'@'127.0.0.1'; GRANT ALL ON *.* TO 'peq'@'localhost';"
date -u +%H:%M:%S
for kind in quarm data_tables login_tables player_tables; do
  for f in $(find . -name "${kind}_*.sql"); do echo "$f"; mariadb peq < "$f"; echo "$?"; done
done
date -u +%H:%M:%S
# The tables the dump leaves out, and what is newer than the dump.
cd "$server"/utils/sql/git/required || exit 1
for f in 2023_09_11_first_to_engage_table 2023_11_25_qs_player_ks_log 2024_07_11_character_reimbursements \
  2024_09_26_spell_modifiers 2024_12_14_Discord 2024_12_21_create_tbl_character_combination_unlocks \
  2024_12_23_player_events_tables 2024_7_20_spell_buckets 2024_9_16_profanity_command 2024_9_6_command_subsetting \
  2025_01_07_character_magelo_stats 2025_3_23_created_account_inventory_table 2025_3_2_start_faction_hits \
  2026_09_25_character_blocked_buffs $(ls | sed 's/\.sql$//' | awk '$0 >= "2026_10_26"'); do
  # The files end their lines as on Windows, and some their last line not at all.
  { tr -d '\r' < "$f.sql"; echo; } | mariadb --force peq 2>&1 | sed "s/^/$f: /" | head -4
done
tr -d '\r' < "$server"/loginserver/login_util/tblloginserversettings.sql | mariadb peq
# What the login server writes and the dump doesn't have.
mariadb peq -e "ALTER TABLE tblLoginServerAccounts ADD COLUMN creationIP varchar(15) NOT NULL DEFAULT '127.0.0.1', ADD COLUMN ForumName varchar(30) NOT NULL DEFAULT 'none';"
# Everybody here comes from one address.
mariadb peq -e "UPDATE rule_values SET rule_value='-1' WHERE rule_name IN ('World:MaxClientsPerIP','World:MaxMulesPerIP');"
# The public server starts every zone beforehand; here they start when somebody comes.
mariadb peq -e "UPDATE rule_values SET rule_value='false' WHERE rule_name='World:DontBootDynamics';"
# No stranger's chat server, though nothing here could reach it.
mariadb peq -e "UPDATE rule_values SET rule_value='127.0.0.1' WHERE rule_name='Quarm:ChatHostname';"
mariadb peq -e "REPLACE INTO logsys_categories (log_category_id, log_category_description, log_to_console) VALUES (13,'Inventory',1),(29,'Trading',1),(77,'Cheat',1);"
mariadb peq -e "show tables like 'logsys%'; select * from logsys_categories where log_to_file > 0 or log_to_console > 0; select count(*) zones from zone; select rule_name, rule_value from rule_values where rule_name like '%PerIP%' or rule_name like '%Speedie%' or rule_name like '%Checksum%';"
mariadb-admin shutdown; sleep 2

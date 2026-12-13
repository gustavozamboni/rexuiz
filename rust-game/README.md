# Règles de partie en Rust

Depuis la racine, `cargo test --workspace --locked` vérifie les règles Rust
sur Linux, macOS ou Windows. `cargo build --workspace --release --locked`
produit la [bibliothèque native du système](../rust-engine/README.md).
Sous Linux, `make -C rust-game check` vérifie en plus l’interface C.

Pour comparer les décisions en jeu, reconstruire le serveur DarkPlacesRM
et `progs.dat` depuis les sources modifiées. Lancer ensuite le binaire du
serveur avec `-rust-gameplay-library <chemin-absolu>`. La bibliothèque se
trouve dans `target/release/` après la compilation Cargo, et dans
`rust-game/target/` après `make -C rust-game`.

Le journal indique la première concordance pour chaque résultat et le premier
écart sur chaque carte. Pour l’horloge, `0` signifie que la partie continue,
`1` que la limite est atteinte et `2` qu’une fin a été forcée. Pour les
prolongations, `0` conserve l’état, `1` ajoute une période chronométrée et
`2` lance la mort subite.

En mode comparaison, QuakeC fournit le résultat utilisé par le jeu. Ajouter
`-rust-gameplay-authority` pour utiliser les décisions Rust. Les anciens noms
`-rust-clock-library` et `-rust-clock-authority` sont toujours acceptés.
Le serveur utilise le résultat QuakeC si la bibliothèque ou le symbole
manque, ou si le résultat est invalide pour la règle.

## Personnalisation du serveur

Les variables suivantes peuvent être définies dans `server.cfg` ou dans la
console d’administration. La valeur `0` rend la décision à QuakeC pour la
règle concernée et conserve le journal de comparaison si Rust est chargé.
La valeur `1` permet à l’option `-rust-gameplay-authority` de sélectionner
la décision Rust. Toutes ces variables valent `1` par défaut.

| Variable | Décision pilotée par Rust |
| --- | --- |
| `sv_rust_clock` | Limite de temps et fin forcée |
| `sv_rust_overtime` | Prolongation chronométrée ou passage en mort subite |
| `sv_rust_match_flow` | Issue à la fin du temps réglementaire ou de la mort subite |
| `sv_rust_warmup` | Fin automatique de l’échauffement |

Les cvars de jeu restent la source de configuration. Les règles propres au
mode gardent la priorité sur la logique générique. Les annonces, traductions
et effets de transition restent dans `1vs1` et les packs de données.

Sur un serveur de test, `g_dm_timelimit` fixe la durée en minutes pour le
deathmatch. `g_timelimit_overtimes` fixe le nombre de périodes et
`g_timelimit_overtime` leur durée en minutes. La commande `endmatch`
permet d’essayer la fin forcée.

Pour l’échauffement, `g_warmup` active le mode et `g_warmup_limit` choisit
sa durée en secondes. Une valeur négative laisse l’échauffement sans limite.
La valeur `0` hérite de la limite de match positive, exprimée en minutes.

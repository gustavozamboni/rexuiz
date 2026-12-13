# Portage du moteur DarkPlacesRM vers Rust

Le module PK3 recherche et décode la fin du répertoire central ZIP ainsi que
les en-têtes de ses entrées. Il lit aussi les longueurs de l’en-tête local
pour retrouver les premiers octets d’un fichier dans l’archive.
Il conserve la recherche de la dernière signature suivie d’un en-tête
complet, y compris avec un commentaire ZIP de longueur maximale. Il recalcule
les positions quand des octets précèdent le ZIP, comme dans une archive
auto-extractible. Le moteur contrôle les bornes du répertoire et monte les
fichiers avec le système de fichiers habituel. Le parcours des entrées suit
la longueur complète des noms, champs supplémentaires et commentaires ZIP,
même quand DarkPlacesRM raccourcit un nom pour son système de fichiers.
Les tailles des fichiers restent lues dans le répertoire central, y compris
pour les ZIP écrits en flux continu avec des descripteurs de données.

Les lectures intégrales de fichiers PK3 compressés peuvent utiliser le
décodeur DEFLATE natif Rust de `miniz_oxide`. Ce chemin vérifie les tailles
déclarées et ne s’applique qu’aux fichiers de 32 Mio ou moins, côté compressé
et décompressé. Le mode comparaison vérifie les octets contre zlib. Le mode
Rust utilise zlib si le décodage échoue ou si le fichier dépasse la limite.
Les lectures par morceaux et les déplacements dans un fichier utilisent zlib.

Le module PAK classique décode la position du répertoire et les positions
des fichiers. DarkPlacesRM garde le traitement des noms, l’ordre de priorité
des packs et les entrées vides utilisées par les configurations existantes.
Le moteur contrôle les bornes par rapport à la taille de l’archive et ignore
une entrée hors limites en conservant les autres fichiers du pack.

Depuis la racine, `cargo test --workspace --locked` vérifie les deux modules
Rust. `cargo build --workspace --release --locked` construit les bibliothèques
pour le système et l’architecture de la chaîne Rust utilisée. Sur Linux,
`make -C rust-engine check all` reste disponible.

| Système | Module moteur dans `target/release/` | Module jeu dans `target/release/` |
| --- | --- | --- |
| Linux | `librexuiz_engine.so` | `librexuiz_game.so` |
| macOS | `librexuiz_engine.dylib` | `librexuiz_game.dylib` |
| Windows | `rexuiz_engine.dll` | `rexuiz_game.dll` |

Utiliser une bibliothèque de même architecture que le processus DarkPlacesRM,
par exemple ARM64 ou x86_64. Après avoir reconstruit DarkPlacesRM, passer le
chemin absolu à la bibliothèque du système. Sous Windows, un chemin absolu
commence par un lecteur et un séparateur ou un préfixe UNC. Entourer le chemin
de guillemets s’il contient des espaces.

| Option | Effet |
| --- | --- |
| `-rust-engine-library <chemin-absolu>` | Comparer les lecteurs d’archives Rust et C |
| `-rust-engine-authority` | Choisir le résultat Rust lorsqu’il est disponible et que ses bornes sont valides |
| `-rust-engine-no-inflate` | Garder zlib pour la décompression tout en activant les autres étapes Rust |

Une bibliothèque peut seulement prendre en charge PAK ou PK3. Les anciennes
bibliothèques restent compatibles avec les étapes qu’elles exportent. Quand
un décodeur manque ou renvoie un résultat hors limites, le
moteur choisit le décodage C pour l’étape concernée. Les interfaces exportées
décrivent les tailles, les unités et la durée de vie des données échangées.

Le choix du module moteur est indépendant du choix des règles du jeu.
Il est fait au lancement car le moteur monte les archives avant la VM et
la lecture de `server.cfg`. Le format et la priorité des PK3 personnalisés
continuent de suivre les règles existantes du système de fichiers.

Le chargement natif sur les cibles mobiles reste à valider séparément avec
leur chaîne de compilation et leur mécanisme de distribution.

La [matrice GitHub Actions](../.github/workflows/rust-portability.yml) est
prévue pour compiler et tester les modules Rust sous Linux x86_64,
Windows x86_64, macOS ARM64 et macOS Intel. Elle couvre les bibliothèques
Rust. Le chargement du client ou du serveur DarkPlacesRM se vérifie lors
des essais avec les binaires du jeu sur chaque système.

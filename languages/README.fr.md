# Scorpion's Rebar : Resizable BAR pour les cartes NVIDIA et AMD

[English](../README.md) · [简体中文](README.zh-CN.md) · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · [Русский](README.ru.md) · [Türkçe](README.tr.md) · **Français** · [日本語](README.ja.md) · [Magyar](README.hu.md)

> Ceci est une version courte. La [page en anglais](../README.md) contient tout et est toujours la plus à jour. À partir de la version 1.9.3 (pour l'instant une [version de test](https://github.com/Wallsy19/scorpions-rebar/releases/tag/v1.9.3-test.12)), l'installateur et le programme Games parlent aussi français : ils suivent la langue de Windows, et la liste en haut à droite permet d'en choisir une autre. L'écran de la clé USB elle-même est en anglais.

**Vous parlez français ? Aidez-nous !** Aucun francophone n'a encore relu cette page, nous ne pouvons donc pas garantir que tout y est juste. Si vous voulez, [aidez-nous à la corriger](https://github.com/Wallsy19/scorpions-rebar/issues/new?template=translation.yml) : envoyez simplement la phrase qui ne va pas et comment vous la diriez. Pas besoin de savoir programmer.

Une clé USB donne Resizable BAR aux cartes **NVIDIA** et **AMD** quand le BIOS ne le peut pas, **sans rien flasher** : pas de BIOS modifié, aucun changement sur la carte. Un petit programme sur la clé USB ouvre la grande fenêtre, puis démarre Windows ou Linux (Linux n'a pas encore été essayé).

- **Pour tous les jeux et programmes**, jusqu'au redémarrage. À chaque fois que vous allumez le PC, démarrez-le depuis la clé USB.
- **Facile à annuler.** Redémarrez sans la clé USB et la grande fenêtre disparaît. Seuls les réglages du pilote graphique que vous avez changés restent, jusqu'à ce que vous les annuliez.
- **Avec Secure Boot (démarrage sécurisé) désactivé ou activé.**
- **Gratuit.**

**[Télécharger la dernière version](https://github.com/Wallsy19/scorpions-rebar/releases/latest)**

> [!NOTE]
> Rien n'est flashé, donc aucun flash raté ne peut rendre votre carte mère inutilisable. Je l'utilise sur mon propre PC, et jusqu'ici personne n'a signalé de dégât. Si un démarrage se passe mal, maintenez le bouton d'alimentation, retirez la clé USB et rallumez le PC comme d'habitude. Si l'écran reste noir, sans même l'image du BIOS, débranchez le câble d'alimentation pendant 30 secondes. Enregistrez d'abord votre travail et, si vous utilisez BitLocker, gardez votre clé de récupération à portée de main. Lisez [Avant de commencer](#avant-de-commencer).

## Est-ce que ça marche avec ma carte ?

| État | Carte |
|---|---|
| ✅ Ça marche (essayé par nous ou par des utilisateurs) | GTX 1650, GTX 1660 Super, GTX 1660 Ti, RTX 2060 6 GB, RTX 2060 12 GB, RTX 2060 Super, RTX 2070, RTX 2070 Super, RTX 2080 Super, RTX 2080 Ti, RTX 3060 12 GB, GTX 1080 Ti (version de test), AMD RX 6750 GRE 12 GB, AMD RX 6600, AMD RX 6600M, AMD RX 560 4 GB |
| 🟡 Pas encore essayé : dites-nous ce que ça donne | Les autres RTX 20 et GTX 16 ; sur les cartes mères dont le BIOS n'a pas l'option Resizable BAR, les RTX 30, 40 et 50 et les AMD RX 400 à RX 9000, RX Vega et Radeon VII ; les autres GTX 10 et la Titan V, seulement avec une [version de test](https://github.com/Wallsy19/scorpions-rebar/releases/tag/v1.9.3-test.12) |
| ❌ Impossible | GTX 900 et plus anciennes ; AMD R9, R7 et plus anciennes ; puces graphiques intégrées au processeur ; cartes mères sans UEFI |

Votre carte n'a pas encore été essayée ? La première fois, appuyez sur **R** : cela crée seulement un rapport et ne change rien. [Envoyez-le-nous](https://github.com/Wallsy19/scorpions-rebar/issues/new/choose), s'il vous plaît.

Vous avez une RTX 30 ou plus récente, ou une AMD, et votre BIOS a l'option Resizable BAR ? Utilisez cette option : vous n'avez pas besoin de la clé USB.

## Avant de commencer

- Dans les réglages du BIOS, **activez Above 4G Decoding**. Ce réglage n'existe pas ? Sur un PC de bureau, il n'est plus toujours nécessaire : la [version de test](https://github.com/Wallsy19/scorpions-rebar/releases/tag/v1.9.3-test.12) peut s'en passer.
- Le PC doit pouvoir démarrer en UEFI. Si Windows a été installé à l'ancienne (dans `msinfo32`, le mode BIOS n'est pas *UEFI*), cela marche aussi sur la plupart des cartes mères : l'installateur ajoute les fichiers de démarrage qui manquent.
- **BitLocker ou chiffrement de l'appareil :** gardez votre **clé de récupération** à portée de main, Windows peut vous la demander.
- ⚠️ **Si vous choisissez une clé USB dans l'installateur, tout ce qu'elle contient est effacé.**

## Comment l'utiliser

1. Téléchargez `Scorpions-Rebar-<version>-Setup.exe` depuis [Releases](https://github.com/Wallsy19/scorpions-rebar/releases/latest) et ouvrez-le (Windows 10 et 11). L'installateur n'a pas de certificat payant, Windows peut donc afficher un avertissement comme *Windows a protégé votre ordinateur* : cliquez sur *Informations complémentaires*, puis sur *Exécuter quand même*.
2. Choisissez votre clé USB et cliquez sur **Créer**. L'installateur prend la version qui convient, selon que Secure Boot est activé ou non, et vous dit quoi faire ensuite. Avec une RX 400, RX 500, RX Vega ou Radeon VII, il demande aussi s'il doit activer le réglage dont le pilote d'AMD a besoin : cliquez sur *Oui*.
3. Redémarrez, ouvrez le menu de démarrage (F12 chez Gigabyte, F8 chez ASUS, F11 chez MSI et ASRock) et choisissez la ligne `UEFI:` de la clé USB.
4. Appuyez sur une touche :

   | Touche | Ce qu'elle fait |
   |---|---|
   | **Enter** (ou attendez 10 secondes) | Démarre le système avec la grande fenêtre |
   | **N** | Démarre le système comme d'habitude |
   | **R** | Crée seulement un rapport ; ne change rien |

5. L'écran peut rester noir une ou deux minutes. Si rien n'apparaît après 5 minutes, maintenez le bouton d'alimentation, retirez la clé USB et rallumez le PC comme d'habitude.
6. Dans Windows, ouvrez `Scorpions-Rebar-Games.exe` sur la clé USB. Avec une carte NVIDIA, cliquez sur **Activer pour tous mes jeux** : sinon, le pilote de NVIDIA n'utilise pas la grande fenêtre dans la plupart des jeux. Avec une carte AMD, il vous montre si le pilote d'AMD l'utilise.

**Est-ce activé ?** Dans *GPU-Z*, ouvrez *Advanced* et choisissez *Resizable BAR* : regardez la taille de la fenêtre. Sans le programme, elle est de 256 MB. C'est la taille qui compte : avec les GTX 16 et RTX 20, l'application de NVIDIA dit toujours non, et c'est normal.

## Avec Secure Boot activé

La première fois seulement, vous devez approuver la clé de ce projet. Les écrans bleus sont en anglais :

1. *Security Violation* : appuyez sur Enter.
2. *Press any key to perform MOK management* : appuyez sur une touche dans les 10 secondes.
3. Choisissez **Enroll key from disk**, puis la clé USB, puis `scorpions-rebar.cer`.
4. Choisissez **View key 0** pour vérifier la clé. Sous *[Fingerprint]*, il doit y avoir :

   ```
   d6 a7 e5 2c 84 6c a2 80 67 7f
   ed 4c 03 9e 1a f9 ba b5 de 8d
   ```

   Si ce n'est pas la même, n'allez pas plus loin : choisissez **Continue**, puis **No**. Si c'est la même : appuyez sur Enter, choisissez **Continue**, puis **Yes**.
5. Choisissez **Reboot** et démarrez à nouveau depuis la clé USB.

## À quoi s'attendre

N'attendez pas de miracle : certains jeux vont plus vite, d'autres pareil, d'autres plus lentement. **Trouver le meilleur**, dans le programme Games, mesure un jeu avec différents réglages et vous dit lequel est le meilleur.

Le programme de la clé USB ne lit et ne modifie ni les fichiers ni la mémoire d'aucun jeu, et n'installe aucun pilote.

## Si ça ne marche pas

Redémarrez sans la clé USB. Ensuite, [envoyez-nous un rapport](https://github.com/Wallsy19/scorpions-rebar/issues/new/choose) avec le fichier `scorpions-rebar.txt` de la clé USB. Vous pouvez écrire en français. Dites-le-nous aussi si ça a marché !

Plus de détails sur la page en anglais : [cartes AMD](../README.md#amd-cards), [Secure Boot](../README.md#with-secure-boot-on), [problèmes et solutions](../README.md#if-it-does-not-work).

## Licence

Le code est ouvert, sous la [GNU GPL, version 3](../LICENSE.md) : vous pouvez l'utiliser gratuitement, le partager, le modifier et publier votre propre version, toujours sous la même licence et avec le code source. Le [crédit](../CREDIT.md) doit rester dans chaque copie et dans chaque version modifiée, et une version modifiée doit dire qu'elle l'est. Ce sont les textes en anglais qui font foi. Le crédit est cette ligne :

```
Scorpion's Rebar by Wallsy: https://github.com/Wallsy19/scorpions-rebar
```

Les seuls téléchargements officiels sont sur la page [Releases](https://github.com/Wallsy19/scorpions-rebar/releases) de ce projet. NVIDIA et AMD n'ont ni créé, ni soutenu, ni approuvé ce projet.

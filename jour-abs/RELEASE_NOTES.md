## 下载 / Téléchargement

| 系统 / Système | 文件 / Fichier |
| --- | --- |
| Windows 10/11 | `Super Xiaona_…_x64-setup.exe` |
| macOS 11+（Apple 芯片和 Intel 都可以 / puce Apple et Intel） | `Super Xiaona_…_universal.dmg` |

## 1.1.5

- **已装 1.1.4 的用户**：打开软件会出现更新提示，点「Mettre à jour」即可。
  *Si vous avez déjà la 1.1.4 : cliquez sur « Mettre à jour » au lancement.*
- **修复 prime 对比**：prime 现在优先读文件**第一个汇总表**里的「Primes (€)」（包含你手动修改过的数字）；汇总表里找不到这个人时，才用「Fiche employés」里的数字。以前只读后者，所以月份之间的对比可能把「原始数字」和「调整后的数字」比较，显示出并不存在的涨幅。
  *Correction de la comparaison des primes : la prime est lue en priorité dans le tableau récapitulatif (premier onglet), avec vos modifications ; à défaut, dans « Fiche employés ». Auparavant seule « Fiche employés » était lue, ce qui pouvait comparer une prime d'origine à une prime ajustée et afficher une hausse inexistante.*

## 1.1.4

- **已装 1.1.3 的用户**：打开软件会出现更新提示，点「Mettre à jour」即可。
  *Si vous avez déjà la 1.1.3 : cliquez sur « Mettre à jour » au lancement.*
- **修复**：按整周导出的文件（例如 10 月是 28/09–01/11）以前会被误认成 9 月，并错误提示「不是上个月」。现在按日期范围正中间所在的月份判断，所以认成 10 月。
  *Correction : un export par semaines entières (ex. octobre : 28/09–01/11) était pris pour septembre et affichait à tort « Ce n'est pas le mois juste avant ». Le mois est maintenant déterminé par le milieu de la période.*

## 1.1.3

- **已装 1.1.1 或 1.1.2 的用户**：打开软件会出现更新提示，点「Mettre à jour」即可。
  *Si vous avez déjà la 1.1.1 ou la 1.1.2 : cliquez sur « Mettre à jour » au lancement.*
- **规则修改**：当月合计里，多做的天数会抵掉缺勤天数。例如缺勤 0,5 天、多做 1,5 天：以前 JOUR ABS 显示 0,5，现在显示 0，JOURS EN + 显示 1，净值 −1。每周的明细不变。
  *Sur le total du mois, les jours en plus compensent les absences. Exemple : 0,5 j d'absence et 1,5 j en plus donnent désormais JOUR ABS 0, JOURS EN + 1, net −1. Le détail par semaine ne change pas.*

## 1.1.2

- **已装 1.1.1 的用户**：打开软件会出现更新提示，点「Mettre à jour」即可，不用重新下载。
  *Si vous avez déjà la 1.1.1 : un bandeau « Mettre à jour » apparaît au lancement, sans réinstaller.*
- **全新界面**：左侧栏显示四项检查和数量，「Enregistrer」始终在侧栏里，保存后会显示「Enregistré」。
  *Nouvelle interface : menu à gauche avec les quatre vérifications ; « Enregistrer » reste dans le menu et l'état « Enregistré » s'y affiche.*
- **新增「员工总览」**：每个员工一行，直接看到 JOUR ABS、JOURS EN +、净值、工作天数、9 小时以上的天数和 prime 涨跌；可搜索，可只看需要检查的人。
  *Nouvelle vue « Employés » : JOUR ABS, JOURS EN +, net, jours, journées de 9 h ou plus et évolution des primes, avec recherche et filtre « À vérifier ».*
- **9 小时以上改为日历格子**：每人一行，一个方格代表一天，颜色越深工时越长；排班重复的情况放在最上面。
  *« Journées ≥ 9 h » en calendrier : une ligne par employé, un carré par jour ; les créneaux planifiés deux fois sont en tête.*
- **导入分成两个位置**：「本月文件」和「上月文件（可选，用来比较 prime）」。仍然可以一次拖入两个文件。
  *Deux emplacements d'import : « Mois à traiter » et « Mois précédent (facultatif) » ; deux fichiers déposés ensemble fonctionnent toujours.*
- **规则修正**：CDI/CDD（35 小时及以上）整周没有任何排班记录时，这一周记 5 天 JOUR ABS。
  *Correction : une semaine entière sans aucune ligne de planning compte 5 JOUR ABS pour un CDI/CDD de 35 h ou plus.*

## 1.1.1

- **软件内自动更新**：以后有新版本时，打开软件会出现提示，点「Mettre à jour」即可下载安装并自动重启，不用再手动下载。**这一版需要手动安装一次**，之后都自动更新。
  *Mise à jour intégrée : quand une nouvelle version sort, un bandeau apparaît au lancement ; « Mettre à jour » l'installe et redémarre l'application. **Installez cette version une fois à la main**, les suivantes arriveront automatiquement.*
- 工作时长记录改为 **9 小时及以上**（以前是超过 9 小时）。/ Les journées de **9 h ou plus** sont désormais signalées (auparavant : plus de 9 h).
- 启动时软件会联网检查是否有新版本（只检查版本，不上传任何文件）。/ Au lancement, l'application vérifie en ligne si une nouvelle version existe (aucun fichier n'est envoyé).

## 新功能

- 全新界面（shadcn），新 logo。
- **每天 9 小时及以上**：同一天所有班次相加，只算当月的日子；按员工分组显示。
- **同一时段排了两次班**：只算较短的那个班次（例如 4 h + 4,75 h，而不是 14 h），并单独列出，方便在排班系统里改正。
- **奖金（prime）上涨**：本月奖金高于 250 € 且比上个月高。可以同时拖入两个月的文件，顺序随意。
- JOUR ABS 计算规则不变。

## Nouveautés

- Nouvelle interface et nouveau logo.
- **Journées de 9 h ou plus**, par employé (tous services cumulés, jours du mois uniquement).
- **Créneaux planifiés deux fois** : comptés une seule fois (le service le plus court), et listés pour correction dans le planning.
- **Primes supérieures à 250 € et en hausse** par rapport au mois précédent : déposez les deux mois ensemble, dans n'importe quel ordre.
- Calcul JOUR ABS inchangé.

## 第一次打开 / Première ouverture

本程序没有付费的开发者签名，系统第一次会提示风险，处理一次即可。
L'application n'est pas signée : le système affiche un avertissement la première fois.

- **macOS**：打开 DMG，把 Super Xiaona 拖进「应用程序」。第一次打开如果提示「无法验证开发者」：按住 control 点图标 →「打开」；或在「系统设置 → 隐私与安全性」底部点「仍要打开」。
  *Glissez l'app dans Applications ; au premier lancement : clic droit → Ouvrir, ou Réglages Système → Confidentialité et sécurité → « Ouvrir quand même ».*
- **Windows**：如果出现「Windows 已保护你的电脑」，点「更多信息」→「仍要运行」。
  *Si « Windows a protégé votre ordinateur » s'affiche : « Informations complémentaires » → « Exécuter quand même ».*

文件只在本机处理，不会上传。/ Les fichiers sont traités sur l'ordinateur, rien n'est envoyé sur internet.

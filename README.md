<!-- appfactory:hero:start -->
<div align="center">

<p><img src="docs/brand/logo.svg" alt="Trigenys BI logo" width="148" /></p>

# Trigenys BI

### La puissance des données, sans la complexité.

**Une plateforme décisionnelle indépendante, pensée pour rendre l'analyse avancée accessible sans sacrifier la rigueur des calculs ni la maîtrise des données.**

[![Stage: Design](https://img.shields.io/badge/Stage-Design-orange)](#maturite)
[![Desktop: Rust + Tauri](https://img.shields.io/badge/Desktop-Rust%20%2B%20Tauri-263238)](#architecture)
[![Governance: RAIDER](https://img.shields.io/badge/Governance-RAIDER-6d28d9)](#engineering)
[![Delivery: AppFactory](https://img.shields.io/badge/Delivery-AppFactory-0969da)](#engineering)

[**Vision**](#vision) · [**Architecture**](#architecture) · [**Roadmap**](#roadmap) · [**Engineering**](#engineering) · [**Limites**](#limites)

</div>

---
<!-- appfactory:hero:end -->

## Vision

Transformer des données en décisions, sans imposer à chaque analyste une maîtrise du code. Trigenys BI vise une alternative indépendante aux outils décisionnels traditionnels : une expérience accessible, avec les fonctions avancées disponibles progressivement et non verrouillées par l'interface.

**Un même produit, trois niveaux d'expérience envisagés :** Essentiel (import et indicateurs guidés), Analyste (modèles, mesures et transformations), Expert (expressions, sécurité et automatisations).

## Maturite

**Design — fondation technique initialisée.** Le socle complet VetroBI v0.13.0 est importé sous `apps/desktop/` (frontend et backend). Les fonctionnalités amont restent à qualifier dans Trigenys BI ; aucune livraison produit n'est annoncée.

| Capacité cible | État |
| --- | --- |
| Préparation visuelle type Power Query | Planifié |
| Modèle sémantique et DAX | Qualification préalable |
| Lecture PBIX/PBIP et migration | Recherche |
| Rapports interactifs et export | Planifié |
| Sécurité, partage et rafraîchissement | Planifié |

## Architecture

```mermaid
flowchart LR
  A[Excel / CSV / SQL] --> B[Adaptateurs et préparation]
  B --> C[Modèle sémantique]
  C --> D[Moteur analytique à qualifier]
  D --> E[Rapports et indicateurs]
  E --> F[Desktop Tauri / React]
```

Socle retenu : VetroBI. Les autres composants seront intégrés aux frontières définies dans [ADR-001](docs/architecture/ADR-001-reuse-first-assembly.md) : [VetroBI](https://github.com/ludoviciphilip/VetroBI), [DashCraft](https://github.com/Jxck-S/dashcraft), [MetricCraft](https://github.com/UCSLabs/metriccraft) et [dax-rs](https://github.com/daxrs/dax-rs). Le code VetroBI est importé à révision fixe, avec sa licence 0BSD ; les dépendances, la conformité et la redistribution restent à qualifier avant livraison.

## Roadmap

- **Foundation** — inventaire de réutilisation, exigences, licences, architecture et corpus synthétique.
- **POC** — qualification comparative DAX, M, formats Microsoft et performances.
- **MVP** — import, préparation, relations, mesures et rapport sur données synthétiques.
- **Hardening** — sécurité, fiabilité des calculs, ergonomie et mesures de capacité.
- **Release** — artefacts reproductibles, qualification des installateurs et validation pilote.

## Engineering

RAIDER / Reuse First : [AppFactory](https://github.com/Trigenys/appfactory) et [Trigenys Engineering OS](https://github.com/Trigenys/trigenys-engineering-os). CI impact-aware, FinOps, Project Automation et releases doivent réutiliser les contrats existants. Voir [fondation](docs/FOUNDATION.md), [issues](https://github.com/Trigenys/trigenys-bi/issues) et [Actions](https://github.com/Trigenys/trigenys-bi/actions).

Démarrage local du socle amont (Node 22, pnpm 12, Rust et prérequis Tauri) :

```bash
cd apps/desktop
pnpm install --frozen-lockfile
pnpm tauri dev
```

## Limites

Pas de parité intégrale avec Power BI, de certification ou de support production à ce stade. Produit indépendant, non affilié à Microsoft. Aucune donnée client réelle, aucun secret ni export de facturation dans le dépôt public. La licence amont est conservée ; les obligations des dépendances, l'identité de l'installateur, les clés de mise à jour et la licence du produit restent à qualifier avant redistribution. Le socle brut n'est pas une release Trigenys.


<!-- appfactory:hero:start -->
<div align="center">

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

<p align="center">
  <img src="docs/brand/logo.svg" alt="Trigenys BI logo" width="148" />
</p>

## Vision

Transformer des données en décisions, sans imposer à chaque analyste une maîtrise du code. Trigenys BI vise une alternative indépendante aux outils décisionnels traditionnels : une expérience accessible, avec les fonctions avancées disponibles progressivement et non verrouillées par l'interface.

**Un même produit, trois niveaux d'expérience envisagés :** Essentiel (import et indicateurs guidés), Analyste (modèles, mesures et transformations), Expert (expressions, sécurité et automatisations).

## Maturite

**Design — fondation technique initialisée.** Le squelette desktop est fourni par AppFactory ; aucune fonctionnalité décisionnelle n'est annoncée comme livrée.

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

Architecture cible, non implémentée. Les moteurs candidats seront étudiés séparément : [VetroBI](https://github.com/ludoviciphilip/VetroBI), [DashCraft](https://github.com/Jxck-S/dashcraft), [MetricCraft](https://github.com/UCSLabs/metriccraft) et [dax-rs](https://github.com/daxrs/dax-rs). Aucun code tiers n'est adopté avant audit juridique et tests de conformité.

## Roadmap

- **Foundation** — inventaire de réutilisation, exigences, licences, architecture et corpus synthétique.
- **POC** — qualification comparative DAX, M, formats Microsoft et performances.
- **MVP** — import, préparation, relations, mesures et rapport sur données synthétiques.
- **Hardening** — sécurité, fiabilité des calculs, ergonomie et mesures de capacité.
- **Release** — artefacts reproductibles, qualification des installateurs et validation pilote.

## Engineering

RAIDER / Reuse First : [AppFactory](https://github.com/Trigenys/appfactory) et [Trigenys Engineering OS](https://github.com/Trigenys/trigenys-engineering-os). CI impact-aware, FinOps, Project Automation et releases doivent réutiliser les contrats existants. Voir [fondation](docs/FOUNDATION.md), [issues](https://github.com/Trigenys/trigenys-bi/issues) et [Actions](https://github.com/Trigenys/trigenys-bi/actions).

Démarrage du squelette (Node 24, Rust et prérequis Tauri) :

```bash
npm install
npm run tauri dev
```

## Limites

Pas de parité intégrale avec Power BI, de certification ou de support production à ce stade. Produit indépendant, non affilié à Microsoft. Aucune donnée client réelle, aucun secret ni export de facturation dans le dépôt public. La licence du produit et les obligations des dépendances restent à statuer avant redistribution de code tiers.


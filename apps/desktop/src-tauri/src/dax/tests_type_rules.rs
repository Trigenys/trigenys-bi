use serde_json::Value as JsonValue;
    use super::*;

    #[test]
    fn integer_plus_integer_stays_integer() {
        assert_eq!(DaxValue::Integer(2).dax_add(&DaxValue::Integer(3)), DaxValue::Integer(5));
    }

    #[test]
    fn division_always_decimal() {
        assert_eq!(DaxValue::Integer(10).dax_div(&DaxValue::Integer(4)), DaxValue::Decimal(2.5));
        match DaxValue::Currency(50_000).dax_div(&DaxValue::Currency(20_000)) {
            DaxValue::Decimal(v) => assert!((v - 2.5).abs() < 1e-9),
            other => panic!("expected Decimal, got {:?}", other),
        }
    }

    #[test]
    fn currency_times_integer_stays_currency_and_rounds_to_4_decimals() {
        // $10.3333 * 3 = $30.9999, stored scaled by 10_000 -> exact cents-ish precision
        let price = DaxValue::Currency(103_333); // 10.3333
        let qty = DaxValue::Integer(3);
        match price.dax_mul(&qty) {
            DaxValue::Currency(c) => assert_eq!(c, 309_999),
            other => panic!("expected Currency, got {:?}", other),
        }
    }

    #[test]
    fn decimal_poisons_the_result() {
        assert_eq!(DaxValue::Integer(1).dax_add(&DaxValue::Decimal(0.5)), DaxValue::Decimal(1.5));
    }

    #[test]
    fn blank_arithmetic_stays_blank_when_both_sides_or_unary_are_blank() {
        assert_eq!(DaxValue::Blank.dax_add(&DaxValue::Blank), DaxValue::Blank);
        assert_eq!(DaxValue::Blank.dax_sub(&DaxValue::Blank), DaxValue::Blank);
        assert_eq!(DaxValue::Blank.dax_neg(), DaxValue::Blank);
        assert_eq!(DaxValue::Blank.dax_add(&DaxValue::Integer(1)), DaxValue::Integer(1));
    }

    #[test]
    fn blank_coercion_matches_dax() {
        // BLANK + 1 = 1
        assert_eq!(DaxValue::Blank.dax_add(&DaxValue::Integer(1)), DaxValue::Integer(1));
        // BLANK & "a" = "a"
        assert_eq!(format!("{}{}", DaxValue::Blank.as_display_string(), "a"), "a");
        // BLANK = 0 is TRUE (loose equality)
        assert!(DaxValue::Blank.dax_equals(&DaxValue::Integer(0)));
        // BLANK == 0 is FALSE (strict equality never matches BLANK)
        assert!(!DaxValue::Blank.strict_equals(&DaxValue::Integer(0)));
    }

    #[test]
    fn datetime_arithmetic_and_serial_roundtrip() {
        let d = functions::parse_iso_to_serial("2024-03-01").unwrap();
        let dt = DaxValue::DateTime(d);
        // DateTime + 1 -> next day
        let next = dt.as_date_serial().unwrap() + 1.0;
        assert_eq!(functions::serial_to_iso(next), "2024-03-02");
        // DateTime - DateTime -> Decimal days
        let d2 = functions::parse_iso_to_serial("2024-03-10").unwrap();
        let days = d2 - d;
        assert!((days - 9.0).abs() < 1e-9);
        // Round trip through JSON stays an ISO date (time = 0)
        assert_eq!(dt.to_json(), JsonValue::String("2024-03-01".to_string()));
    }

    #[test]
    fn datetime_with_time_renders_iso_datetime_in_json() {
        let serial = functions::parse_iso_to_serial("2024-03-01T13:30:00").unwrap();
        let dt = DaxValue::DateTime(serial);
        assert_eq!(dt.to_json(), JsonValue::String("2024-03-01T13:30:00".to_string()));
    }

    #[test]
    fn value_key_unifies_numeric_representations_for_filters() {
        assert_eq!(DaxValue::Integer(2024).value_key(), DaxValue::Decimal(2024.0).value_key());
        // Texto "2024" não é o número 2024 (era o bug do canonical_key).
        assert_ne!(DaxValue::Text("2024".into()).value_key(), DaxValue::Integer(2024).value_key());
        assert_ne!(DaxValue::Text("2024".into()).value_key(), DaxValue::DateTime(2024.0).value_key());
        assert_eq!(DaxValue::Text(" Ana ".into()).value_key(), DaxValue::Text("ana".into()).value_key());
        // Valores de filtro chegam como JSON e são convertidos pelo tipo da coluna.
        let a = DaxValue::from_json_as(&JsonValue::from("2024-03-01"), Some(ColumnType::Date)).value_key();
        let b = DaxValue::DateTime(functions::parse_iso_to_serial("2024-03-01").unwrap()).value_key();
        assert_eq!(a, b);
        let n = DaxValue::from_json_as(&JsonValue::from("2024"), Some(ColumnType::Integer)).value_key();
        assert_eq!(n, DaxValue::Integer(2024).value_key());
    }

    #[test]
    fn currency_from_json_rounds_to_4_decimals() {
        let v = DaxValue::from_json_as(&JsonValue::from(10.123456), Some(ColumnType::Currency));
        match v {
            DaxValue::Currency(c) => assert_eq!(c, 101_235), // rounds 10.123456 -> 10.1235
            other => panic!("expected Currency, got {:?}", other),
        }
    }

    #[test]
    fn column_type_inference_from_sync_payload() {
        let raw_rows = vec![
            serde_json::json!({"Qtd": 1, "Valor": 10.5, "Data": "2024-01-01"}).as_object().unwrap().clone(),
            serde_json::json!({"Qtd": 2, "Valor": 20.0, "Data": "2024-01-02"}).as_object().unwrap().clone(),
        ];
        let tbl = DaxTableData::from_json_rows_typed(
            "t",
            vec!["Qtd".into(), "Valor".into(), "Data".into()],
            &raw_rows,
            &[],
        );
        assert!(matches!(tbl.rows[0][tbl.get_col_idx("Qtd").unwrap()], DaxValue::Integer(1)));
        assert!(matches!(tbl.rows[0][tbl.get_col_idx("Valor").unwrap()], DaxValue::Decimal(_)));
        assert!(matches!(tbl.rows[0][tbl.get_col_idx("Data").unwrap()], DaxValue::DateTime(_)));
    }

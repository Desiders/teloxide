use serde_json::{from_value, json, to_value, Value};
use teloxide_types::{EncryptedPassportElement, EncryptedPassportElementKind as Kind};

fn file() -> Value {
    json!({"file_id": "id", "file_unique_id": "unique", "file_size": 1024, "file_date": 123})
}

#[test]
fn type_tag_distinguishes_elements_with_the_same_fields() {
    for (wire, mut value) in [
        ("personal_details", json!({"data": "a"})),
        ("address", json!({"data": "a"})),
        ("passport", json!({"data": "a", "front_side": file()})),
        ("internal_passport", json!({"data": "a", "front_side": file()})),
        ("driver_license", json!({"data": "a", "front_side": file(), "reverse_side": file()})),
        ("identity_card", json!({"data": "a", "front_side": file(), "reverse_side": file()})),
        ("utility_bill", json!({"files": [file()]})),
        ("bank_statement", json!({"files": [file()]})),
        ("rental_agreement", json!({"files": [file()]})),
        ("passport_registration", json!({"files": [file()]})),
        ("temporary_registration", json!({"files": [file()]})),
        ("phone_number", json!({"phone_number": "123"})),
        ("email", json!({"email": "user@example.org"})),
    ] {
        value["type"] = json!(wire);
        value["hash"] = json!("hash");
        let element: EncryptedPassportElement = from_value(value.clone()).unwrap();
        assert_eq!(element.hash, "hash");
        assert_eq!(to_value(&element).unwrap(), value, "{wire}");
        let tag = match element.kind {
            Kind::PersonalDetails(_) => "personal_details",
            Kind::Passport(_) => "passport",
            Kind::DriverLicense(_) => "driver_license",
            Kind::IdentityCard(_) => "identity_card",
            Kind::InternalPassport(_) => "internal_passport",
            Kind::Address(_) => "address",
            Kind::UtilityBill(_) => "utility_bill",
            Kind::BankStatement(_) => "bank_statement",
            Kind::RentalAgreement(_) => "rental_agreement",
            Kind::PassportRegistration(_) => "passport_registration",
            Kind::EncryptedPassportElement(_) => "temporary_registration",
            Kind::PhoneNumber(_) => "phone_number",
            Kind::Email(_) => "email",
        };
        assert_eq!(tag, wire);
    }
}

#[test]
fn document_attachments_are_preserved_and_required_sides_are_checked() {
    let mut value = json!({
        "type": "identity_card", "hash": "hash", "data": "a",
        "front_side": file(), "reverse_side": file(), "selfie": file(), "translation": [file()]
    });
    let element: EncryptedPassportElement = from_value(value.clone()).unwrap();
    assert_eq!(to_value(&element).unwrap(), value);
    let Kind::IdentityCard(card) = element.kind else { panic!("expected an identity card") };
    assert_eq!(card.selfie.unwrap().id.0, "id");
    assert_eq!(card.translation.unwrap().len(), 1);
    value.as_object_mut().unwrap().remove("reverse_side");
    assert!(from_value::<EncryptedPassportElement>(value).is_err());
}

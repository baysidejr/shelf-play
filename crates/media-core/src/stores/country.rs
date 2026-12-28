//! Prices depend on the country. Steam knows its own money for each. GOG has to be told, and sells in US
//! dollars wherever it has nothing better.

pub struct Country {
    pub code: &'static str,
    pub name: &'static str,
    pub gog_money: &'static str,
}

impl std::fmt::Debug for Country {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        to.write_str(self.code)
    }
}

const fn of(code: &'static str, name: &'static str, gog_money: &'static str) -> Country {
    Country {
        code,
        name,
        gog_money,
    }
}

/// Sorted by name.
const ALL: [Country; 45] = [
    of("AR", "Argentina", "USD"),
    of("AU", "Australia", "AUD"),
    of("AT", "Austria", "EUR"),
    of("BE", "Belgium", "EUR"),
    of("BR", "Brazil", "BRL"),
    of("BG", "Bulgaria", "EUR"),
    of("CA", "Canada", "CAD"),
    of("CL", "Chile", "USD"),
    of("CO", "Colombia", "USD"),
    of("HR", "Croatia", "EUR"),
    of("CZ", "Czechia", "EUR"),
    of("DK", "Denmark", "DKK"),
    of("EE", "Estonia", "EUR"),
    of("FI", "Finland", "EUR"),
    of("FR", "France", "EUR"),
    of("DE", "Germany", "EUR"),
    of("GR", "Greece", "EUR"),
    of("HU", "Hungary", "EUR"),
    of("IS", "Iceland", "EUR"),
    of("IN", "India", "USD"),
    of("IE", "Ireland", "EUR"),
    of("IL", "Israel", "USD"),
    of("IT", "Italy", "EUR"),
    of("JP", "Japan", "USD"),
    of("LV", "Latvia", "EUR"),
    of("LT", "Lithuania", "EUR"),
    of("LU", "Luxembourg", "EUR"),
    of("MX", "Mexico", "USD"),
    of("NL", "Netherlands", "EUR"),
    of("NZ", "New Zealand", "USD"),
    of("NO", "Norway", "NOK"),
    of("PE", "Peru", "USD"),
    of("PL", "Poland", "PLN"),
    of("PT", "Portugal", "EUR"),
    of("RO", "Romania", "EUR"),
    of("SK", "Slovakia", "EUR"),
    of("SI", "Slovenia", "EUR"),
    of("ZA", "South Africa", "USD"),
    of("KR", "South Korea", "USD"),
    of("ES", "Spain", "EUR"),
    of("SE", "Sweden", "SEK"),
    of("CH", "Switzerland", "CHF"),
    of("UA", "Ukraine", "USD"),
    of("GB", "United Kingdom", "GBP"),
    of("US", "United States", "USD"),
];

pub fn countries() -> &'static [Country] {
    &ALL
}

pub fn country(code: &str) -> Option<&'static Country> {
    ALL.iter()
        .find(|country| country.code.eq_ignore_ascii_case(code))
}

/// Before somebody chose one, when the system does not say either.
pub fn usual_country() -> &'static Country {
    country("US").expect("it is in the list")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_finds_each_country_once_in_its_place() {
        assert!(ALL.windows(2).all(|pair| pair[0].name < pair[1].name));
        assert_eq!(country("us").unwrap().name, "United States");
        assert!(country("XX").is_none());
    }
}

//! Checked lunar catalogue rows and chart projections. Catalogue frames are
//! kept distinct even though both use east-positive planetocentric degrees.
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::collections::BTreeSet;
use viz_lang_compiler::{Diagnostic, VizResult};

const GAZETTEER_FRAME: &str = "IAU/LOLA 2011; planetocentric latitude, east longitude";
const GAZETTEER_RECORD_FRAME: &str = "Moon IAU/LOLA 2011; planetocentric latitude, east longitude";
const GAZETTEER_SOURCE: &str = "USGS Gazetteer of Planetary Nomenclature Moon center-points KMZ";
const GAZETTEER_URL: &str = "https://planetarynames.wr.usgs.gov/GIS_Downloads";
const APOLLO_FRAME: &str =
    "NASA NSSDC, planetocentric Mean Earth/Polar Axis, DE421; east longitude";
const APOLLO_URL: &str = "https://nssdc.gsfc.nasa.gov/planetary/lunar/lunar_sites.html";
const MAX_RECORDS: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LunarSource {
    Gazetteer,
    Apollo,
}

impl LunarSource {
    fn name(self) -> &'static str {
        match self {
            Self::Gazetteer => "gazetteer",
            Self::Apollo => "apollo",
        }
    }

    fn frame(self) -> &'static str {
        match self {
            Self::Gazetteer => GAZETTEER_FRAME,
            Self::Apollo => APOLLO_FRAME,
        }
    }

    fn chart(self) -> &'static str {
        match self {
            Self::Gazetteer => "lunar_features",
            Self::Apollo => "apollo_sites",
        }
    }

    fn source_url(self) -> &'static str {
        match self {
            Self::Gazetteer => GAZETTEER_URL,
            Self::Apollo => APOLLO_URL,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GazetteerUnits {
    coordinates: String,
    diameter: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApolloUnits {
    coordinates: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GazetteerInput {
    body: String,
    coordinate_frame: String,
    longitude_range: String,
    units: GazetteerUnits,
    source: String,
    features: Vec<GazetteerRecord>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GazetteerRecord {
    name: String,
    #[serde(rename = "type")]
    feature_type: String,
    latitude_deg: f64,
    longitude_deg_east: f64,
    diameter_km: f64,
    frame: String,
    approval: String,
    approval_date: String,
    origin: String,
    quadrangle: String,
    source_url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApolloInput {
    body: String,
    coordinate_frame: String,
    units: ApolloUnits,
    source: String,
    sites: Vec<ApolloRecord>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApolloRecord {
    mission: String,
    site: String,
    latitude_deg: f64,
    longitude_deg_east: f64,
}

/// A catalogue record's verified numeric fields and source metadata. Apollo
/// site rows have no diameter, approval, or quadrangle in their source.
#[derive(Debug, Serialize)]
pub struct LunarFeature {
    pub id: String,
    pub name: String,
    pub feature_type: String,
    pub latitude_deg: f64,
    pub longitude_deg_east: f64,
    pub diameter_km: Option<f64>,
    pub frame: String,
    pub source_url: String,
    pub note: String,
    pub approval: Option<String>,
    pub approval_date: Option<String>,
    pub quadrangle: Option<String>,
}

/// Numeric rows in the matching chart's argument order. Feature IDs are
/// aligned with rows and remain stable when the source collection is reordered.
#[derive(Debug, Serialize)]
pub struct LunarTable {
    pub chart: &'static str,
    pub columns: [&'static str; 2],
    pub rows: Vec<[f64; 2]>,
    pub feature_ids: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct LunarCollection {
    collection: LunarSource,
    coordinate_frame: String,
    coordinate_units: String,
    diameter_units: Option<String>,
    source: String,
    source_url: &'static str,
    features: Vec<LunarFeature>,
    table: LunarTable,
}

impl LunarCollection {
    pub fn features(&self) -> &[LunarFeature] {
        &self.features
    }

    pub fn table(&self) -> &LunarTable {
        &self.table
    }

    pub fn coordinate_frame(&self) -> &str {
        &self.coordinate_frame
    }

    /// Validate a proposed same-frame comparison. Listing both collections for
    /// navigation does not make their coordinates compatible.
    pub fn require_compatible(&self, other: &Self) -> VizResult<()> {
        if self.collection != other.collection
            || self.coordinate_frame != other.coordinate_frame
            || self.coordinate_units != other.coordinate_units
        {
            return Err(Diagnostic::new(
                "E_LUNAR_FRAME",
                "lunar catalogues require an explicit frame conversion before coordinate comparison",
            )
            .details(serde_json::json!({
                "left_frame": self.coordinate_frame, "right_frame": other.coordinate_frame
            })));
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
pub struct LunarCatalogues {
    pub gazetteer: LunarCollection,
    pub apollo: LunarCollection,
}

fn invalid(source: LunarSource, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_LUNAR", message).at(source.name())
}

fn decode<T: DeserializeOwned>(source: LunarSource, value: Value) -> VizResult<T> {
    serde_json::from_value(value).map_err(|error| invalid(source, error.to_string()))
}

fn check_metadata(
    source: LunarSource,
    body: &str,
    frame: &str,
    coordinates: &str,
    records: usize,
) -> VizResult<()> {
    if body != "Moon" || frame != source.frame() {
        return Err(invalid(
            source,
            "body and coordinate frame must match the declared lunar catalogue",
        ));
    }
    if coordinates != "degrees" {
        return Err(invalid(
            source,
            "lunar coordinates must be declared in degrees",
        ));
    }
    if !(1..=MAX_RECORDS).contains(&records) {
        return Err(invalid(
            source,
            format!("expected 1–{MAX_RECORDS} lunar records"),
        ));
    }
    Ok(())
}

fn check_position(source: LunarSource, lat: f64, lon: f64) -> VizResult<()> {
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return Err(invalid(
            source,
            "expected latitude in [-90,90] and east longitude in [-180,180] degrees",
        ));
    }
    Ok(())
}

fn feature_number(url: &str) -> Option<u32> {
    let number = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?
        .strip_prefix("planetarynames.wr.usgs.gov/Feature/")?;
    let id = number.parse::<u32>().ok()?;
    (id != 0 && id.to_string() == number).then_some(id)
}

fn named(text: &str) -> bool {
    !text.trim().is_empty() && !text.chars().any(char::is_control)
}

fn gazetteer(input: GazetteerInput) -> VizResult<LunarCollection> {
    let source = LunarSource::Gazetteer;
    check_metadata(
        source,
        &input.body,
        &input.coordinate_frame,
        &input.units.coordinates,
        input.features.len(),
    )?;
    if input.longitude_range != "-180..180 degrees east" || input.units.diameter != "km" {
        return Err(invalid(
            source,
            "expected signed east longitude and catalogue diameters in kilometres",
        ));
    }
    if input.source != GAZETTEER_SOURCE {
        return Err(invalid(
            source,
            "expected the USGS Gazetteer source declaration",
        ));
    }

    let mut seen = BTreeSet::new();
    let mut features = Vec::with_capacity(input.features.len());
    let mut rows = Vec::with_capacity(input.features.len());
    for record in input.features {
        check_position(source, record.latitude_deg, record.longitude_deg_east)?;
        if record.frame != GAZETTEER_RECORD_FRAME {
            return Err(invalid(
                source,
                "Gazetteer record frame differs from its catalogue",
            ));
        }
        if !record.diameter_km.is_finite() || record.diameter_km <= 0.0 {
            return Err(invalid(
                source,
                "Gazetteer diameter must be a positive finite value",
            ));
        }
        if !named(&record.name)
            || !named(&record.feature_type)
            || record.approval != "Adopted by IAU"
        {
            return Err(invalid(
                source,
                "expected a named, typed and IAU-adopted feature",
            ));
        }
        let number = feature_number(&record.source_url)
            .ok_or_else(|| invalid(source, "invalid USGS feature source URL"))?;
        if !seen.insert(number) {
            return Err(invalid(source, format!("duplicate USGS feature {number}")));
        }
        rows.push([record.latitude_deg, record.diameter_km]);
        features.push(LunarFeature {
            id: format!("usgs-{number}"),
            name: record.name,
            feature_type: record.feature_type,
            latitude_deg: record.latitude_deg,
            longitude_deg_east: record.longitude_deg_east,
            diameter_km: Some(record.diameter_km),
            frame: record.frame,
            source_url: record.source_url,
            note: record.origin,
            approval: Some(record.approval),
            approval_date: Some(record.approval_date),
            quadrangle: Some(record.quadrangle),
        });
    }
    Ok(LunarCollection {
        collection: source,
        coordinate_frame: input.coordinate_frame,
        coordinate_units: input.units.coordinates,
        diameter_units: Some(input.units.diameter),
        source: input.source,
        source_url: source.source_url(),
        table: table(source, ["latitude_deg", "diameter_km"], rows, &features),
        features,
    })
}

fn apollo(input: ApolloInput) -> VizResult<LunarCollection> {
    let source = LunarSource::Apollo;
    check_metadata(
        source,
        &input.body,
        &input.coordinate_frame,
        &input.units.coordinates,
        input.sites.len(),
    )?;
    if input.source != APOLLO_URL {
        return Err(invalid(source, "expected the NASA NSSDC Apollo source URL"));
    }
    let mut seen = BTreeSet::new();
    let mut features = Vec::with_capacity(input.sites.len());
    let mut rows = Vec::with_capacity(input.sites.len());
    for record in input.sites {
        check_position(source, record.latitude_deg, record.longitude_deg_east)?;
        let mission = record
            .mission
            .strip_prefix("Apollo ")
            .filter(|n| matches!(*n, "11" | "12" | "14" | "15" | "16" | "17"))
            .ok_or_else(|| invalid(source, "expected an Apollo lunar landing mission"))?;
        if record.site != "Lunar Module" {
            return Err(invalid(
                source,
                "expected a NASA Lunar Module landing location",
            ));
        }
        if !seen.insert(mission.to_owned()) {
            return Err(invalid(
                source,
                format!("duplicate Apollo mission {mission}"),
            ));
        }
        let id = format!("apollo-{mission}");
        rows.push([record.longitude_deg_east, record.latitude_deg]);
        features.push(LunarFeature {
            id,
            name: record.mission,
            feature_type: "Landing site".into(),
            latitude_deg: record.latitude_deg,
            longitude_deg_east: record.longitude_deg_east,
            diameter_km: None,
            frame: input.coordinate_frame.clone(),
            source_url: input.source.clone(),
            note: record.site,
            approval: None,
            approval_date: None,
            quadrangle: None,
        });
    }
    Ok(LunarCollection {
        collection: source,
        coordinate_frame: input.coordinate_frame,
        coordinate_units: input.units.coordinates,
        diameter_units: None,
        source: input.source,
        source_url: source.source_url(),
        table: table(
            source,
            ["longitude_deg_east", "latitude_deg"],
            rows,
            &features,
        ),
        features,
    })
}

fn table(
    source: LunarSource,
    columns: [&'static str; 2],
    rows: Vec<[f64; 2]>,
    features: &[LunarFeature],
) -> LunarTable {
    LunarTable {
        chart: source.chart(),
        columns,
        rows,
        feature_ids: features.iter().map(|record| record.id.clone()).collect(),
    }
}

/// Check the shipped wire profiles independently and retain both declared frames.
pub fn check_catalogues(gazetteer_data: Value, apollo_data: Value) -> VizResult<LunarCatalogues> {
    Ok(LunarCatalogues {
        gazetteer: gazetteer(decode(LunarSource::Gazetteer, gazetteer_data)?)?,
        apollo: apollo(decode(LunarSource::Apollo, apollo_data)?)?,
    })
}

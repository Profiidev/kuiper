mod common;

#[tokio::test]
#[should_panic(expected = "APPS_NAMESPACE must not be the system namespace kube-system")]
async fn refuses_to_start_with_apps_in_a_system_namespace() {
  common::prepare_env();
  unsafe {
    std::env::set_var("APPS_NAMESPACE", "kube-system");
  }
  backend::App::new().await;
}

#[tokio::test]
#[should_panic(expected = "APPS_NAMESPACE must differ from the namespace of Kuiper itself")]
async fn refuses_to_start_with_apps_next_to_kuiper() {
  common::prepare_env();
  unsafe {
    std::env::set_var("APPS_NAMESPACE", "kuiper");
    std::env::set_var("POD_NAMESPACE", "kuiper");
  }
  backend::App::new().await;
}

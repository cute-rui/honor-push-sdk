pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        exclusiveContent {
            forRepository { maven("https://developer.honor.com/repo/") }
            filter { includeGroup("com.hihonor.mcs") }
        }
        google()
        mavenCentral()
    }
}
rootProject.name = "honor-push"
include(":client", ":sample")

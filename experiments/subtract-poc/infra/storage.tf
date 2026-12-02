resource "aws_ecr_repository" "images" {
  for_each             = local.repositories
  name                 = "${local.project}/${each.key}"
  image_tag_mutability = "IMMUTABLE"
  force_delete         = true

  image_scanning_configuration { scan_on_push = true }
}

resource "aws_db_subnet_group" "poc" {
  name       = local.project
  subnet_ids = values(aws_subnet.database)[*].id
}

resource "aws_rds_cluster" "database" {
  cluster_identifier          = "${local.project}-database"
  engine                      = "aurora-postgresql"
  engine_mode                 = "provisioned"
  engine_version              = "17.7"
  database_name               = "subtract"
  master_username             = "poc_admin"
  manage_master_user_password = true
  storage_encrypted           = true
  db_subnet_group_name        = aws_db_subnet_group.poc.name
  vpc_security_group_ids      = [aws_security_group.database.id]
  backup_retention_period     = 7

  # Keep a final recovery point if this root is destroyed directly.
  final_snapshot_identifier = "${local.project}-database-final"
  skip_final_snapshot       = false

  serverlessv2_scaling_configuration {
    min_capacity = 0.5
    max_capacity = 4
  }
}

resource "aws_rds_cluster_instance" "writer" {
  identifier           = "${local.project}-database-writer"
  cluster_identifier   = aws_rds_cluster.database.id
  instance_class       = "db.serverless"
  engine               = aws_rds_cluster.database.engine
  engine_version       = aws_rds_cluster.database.engine_version
  publicly_accessible  = false
  db_subnet_group_name = aws_db_subnet_group.poc.name
}
